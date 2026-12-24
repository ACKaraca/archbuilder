//! The IFC export of datums: a grid needs two directions of lines (see `parts.rs`); reference planes
//! and work planes are named in the loss report and never written as proxies.

#![allow(clippy::unwrap_used, clippy::too_many_lines, reason = "test code")]

use std::sync::Arc;

use arc_command::{Invocation, Invoker, Permission, Session, Surface};
use arc_doc::graph::Evaluators;
use arc_doc::{Document, DocumentConfig, Snapshot};
use archbuilder_io::{ExportOptions, export_ifc};
use serde_json::{Value as Json, json};

fn run(document: &Document, registry: &arc_command::Registry, command: &str, params: Json) -> Json {
    let session = Session::new(Surface::Ui, [Permission::Read, Permission::Edit]);
    let invocation = Invocation {
        seed: 1_000_003,
        ..Invocation::new(command, params)
    };
    Invoker::new(registry)
        .invoke(document, &session, invocation)
        .unwrap()
        .value
}

#[test]
fn a_grid_of_one_direction_and_the_planes_are_reported_and_not_written() {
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
    run(&document, &registry, "archbuilder.project.new", json!({}));
    run(
        &document,
        &registry,
        "archbuilder.grid.create",
        json!({"start": [0.0, 0.0], "end": [0.0, 5.0]}),
    );
    run(
        &document,
        &registry,
        "archbuilder.reference_plane.create",
        json!({"start": [0.0, 0.0], "end": [5.0, 0.0]}),
    );
    run(
        &document,
        &registry,
        "archbuilder.work_plane.set",
        json!({"target": "Floor 1"}),
    );
    let exported = export_ifc(&document.snapshot(), &ExportOptions::default()).unwrap();
    let mut codes: Vec<&str> = exported
        .report
        .items
        .iter()
        .map(|i| i.reason.as_str())
        .collect();
    codes.sort_unstable();
    // The one grid line has no cross direction, so there is no `IfcGrid`; the planes have no
    // building element.
    assert_eq!(
        codes,
        [
            "ab.io.ifc.datum_not_written",
            "ab.io.ifc.datum_not_written",
            "ab.io.ifc.grid_one_direction"
        ]
    );
    assert_eq!(exported.elements, 0);
    let text = String::from_utf8_lossy(&exported.bytes);
    assert!(!text.contains("IFCGRID") && !text.contains("IFCBUILDINGELEMENTPROXY"));
}

#[test]
fn a_georeferenced_project_is_written_as_a_map_conversion() {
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
    run(&document, &registry, "archbuilder.project.new", json!({}));
    let codes = |document: &Document| -> Vec<String> {
        export_ifc(&document.snapshot(), &ExportOptions::default())
            .unwrap()
            .report
            .items
            .iter()
            .map(|i| i.reason.clone())
            .collect()
    };
    // True north alone is no georeference: nothing is lost.
    run(
        &document,
        &registry,
        "archbuilder.coordinates.set",
        json!({"true_north": "10 deg"}),
    );
    assert!(codes(&document).is_empty());
    run(
        &document,
        &registry,
        "archbuilder.coordinates.set",
        json!({"crs": "EPSG:3067", "eastings": 500000.0, "northings": 6800000.0}),
    );
    assert!(codes(&document).is_empty());
    let out = export_ifc(&document.snapshot(), &ExportOptions::default()).unwrap();
    let text = String::from_utf8_lossy(&out.bytes);
    assert!(text.contains("IFCPROJECTEDCRS('EPSG:3067'"), "{text}");
    assert!(text.contains("IFCMAPCONVERSION("), "no map conversion");
    assert!(text.contains("500000."), "eastings missing");
    // True north of 10 degrees turns the model's x axis in the map and the context's north.
    assert!(
        text.contains(",0.9848077530122081,-0.17364817766693014,$)"),
        "x axis"
    );
}

#[test]
fn the_annotations_of_a_plan_view_are_one_item_of_the_loss_report_per_view() {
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
    run(&document, &registry, "archbuilder.project.new", json!({}));
    let view = archbuilder_model::spatial::objects(
        &document.snapshot(),
        archbuilder_model::types::PLAN_VIEW,
    )[0]
    .id;
    for at in [[0.0, 0.0], [1.0, 1.0]] {
        run(
            &document,
            &registry,
            "archbuilder.annotation.text",
            json!({"view": view, "text": "note", "at": at}),
        );
    }
    let exported = export_ifc(&document.snapshot(), &ExportOptions::default()).unwrap();
    let items: Vec<_> = exported
        .report
        .items
        .iter()
        .filter(|i| i.reason == "ab.io.ifc.annotation_not_written")
        .collect();
    assert_eq!(items.len(), 1);
    assert_eq!(
        items[0].arguments.get("count"),
        Some(&arc_io_common::loss::Argument::Int(2))
    );
    assert!(!String::from_utf8_lossy(&exported.bytes).contains("IFCBUILDINGELEMENTPROXY"));
}

#[test]
fn a20_a_joined_wall_is_written_resolved_and_the_relation_is_named_in_the_loss_report() {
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
    run(&document, &registry, "archbuilder.project.new", json!({}));
    let wall = run(
        &document,
        &registry,
        "archbuilder.wall.create",
        json!({"start": [0.0, 0.0], "end": [5.0, 0.0], "thickness": 0.2, "height": 3.0}),
    )["wall"]
        .clone();
    let column = run(
        &document,
        &registry,
        "archbuilder.column.create",
        json!({"at": [2.5, 0.0], "section": "40x40", "height": 3.0}),
    )["member"]
        .clone();
    // The net volume the file gives the wall, as text of its quantity.
    let net = |document: &Document| {
        let exported = export_ifc(&document.snapshot(), &ExportOptions::default()).unwrap();
        let text = String::from_utf8_lossy(&exported.bytes).into_owned();
        let relation = exported
            .report
            .items
            .iter()
            .filter(|i| i.reason == "ab.io.ifc.body_relation_not_written")
            .count();
        (
            text.contains("'NetVolume',$,$,2.76") || text.contains("'NetVolume',$,$,2.7600"),
            text.contains("'NetVolume',$,$,3."),
            relation,
        )
    };
    // Not joined: the whole wall, and nothing to report.
    assert_eq!(net(&document), (false, true, 0));
    run(
        &document,
        &registry,
        "archbuilder.body.join",
        json!({"first": wall, "second": column}),
    );
    // Joined: the body and the quantity of the wall are without the column's space, once.
    assert_eq!(net(&document), (true, false, 1));
    // The painted sides of the wall are coverings; the wall's own finish is not reduced, and
    // the report says so for the wall.
    let regions = |document: &Document| -> usize {
        export_ifc(&document.snapshot(), &ExportOptions::default())
            .unwrap()
            .report
            .items
            .iter()
            .filter(|i| i.reason == "ab.io.ifc.face_region_finish_not_reduced")
            .count()
    };
    assert_eq!(regions(&document), 0);
    for face in ["exterior", "interior"] {
        run(
            &document,
            &registry,
            "archbuilder.face.paint",
            json!({"host": wall, "face": face, "material": "Tile"}),
        );
    }
    assert_eq!(regions(&document), 1);
}
