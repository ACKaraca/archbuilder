//! The drawing set stays complete and orderly when a building is edited: nothing on a sheet
//! prints over anything else or over the frame, no sheet and no view is empty, every storey has
//! its plan, and nothing is left to add or to lay out.

#![allow(clippy::unwrap_used, clippy::panic, reason = "test code")]

use std::sync::Arc;

use arc_base::Cancel;
use arc_command::{Invocation, Invoker, Permission, Registry, Session, Surface};
use arc_doc::graph::Evaluators;
use arc_doc::{Document, DocumentConfig, Snapshot};
use archbuilder_assist::Rules;
use archbuilder_assist::agent::design::from_brief;
use archbuilder_assist::agent::sentence::brief_from_text;
use archbuilder_assist::agent::{Reach, Task, run_tools};
use archbuilder_assist::complete::{Part, Scene, complete, tidy};
use archbuilder_model::{sheet, sheet_layout, spatial, types, view};
use serde_json::{Value, json};

fn generated(registry: &Registry, text: &str) -> Snapshot {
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
    let session = Session::new(Surface::Ui, [Permission::Read, Permission::Edit]);
    Invoker::new(registry)
        .invoke(
            &document,
            &session,
            Invocation::new("archbuilder.project.new", json!({})),
        )
        .unwrap();
    from_brief(
        registry,
        &document.snapshot(),
        &brief_from_text(text, "tr"),
        "tr",
        5,
        &Cancel::new(),
        None,
    )
    .unwrap()
    .preview
    .unwrap()
}

/// What an edit through the tools leaves.
fn edited(registry: &Registry, snapshot: &Snapshot, tool: &str, input: Value) -> Snapshot {
    let task = Task {
        text: "",
        snapshot,
        selection: &[],
        reach: Reach::default(),
        language: "tr",
        seed: 3,
        earlier: None,
    };
    let calls = [(tool.to_owned(), input)];
    let (answers, outcome) = run_tools(registry, &task, &calls, &Cancel::new()).unwrap();
    if let Err(reason) = &answers[0] {
        panic!("{tool}: {reason}");
    }
    outcome.preview.unwrap()
}

fn in_order(snapshot: &Snapshot, when: &str) {
    assert_eq!(
        sheet_layout::faults(snapshot),
        Vec::<String>::new(),
        "{when}"
    );
    // Of buildings alike one is drawn, so a storey is looked for by its name.
    let storeys = spatial::objects(snapshot, types::STOREY);
    let name = |s: &arc_doc::Object| types::text(&s.values, 0).unwrap_or_default().to_owned();
    let drawn: Vec<String> = storeys
        .iter()
        .filter(|s| {
            view::of_storey(snapshot, s.id)
                .iter()
                .any(|v| sheet::viewport_of_view(snapshot, v.id).is_some())
        })
        .map(|s| name(s))
        .collect();
    for storey in &storeys {
        if !spatial::walls(snapshot, storey.id).is_empty() {
            let name = name(storey);
            assert!(
                drawn.contains(&name),
                "{when}: {name} has no plan on a sheet"
            );
        }
    }
    let rules = Rules::named("default").unwrap();
    let again = complete(
        Part::Drawings,
        &Scene {
            snapshot,
            buildings: &[],
            rules: &rules,
            turkish: true,
            site: None,
        },
    )
    .unwrap();
    let missing: Vec<&str> = again
        .steps
        .iter()
        .map(|s| s.command.as_str())
        .filter(|c| {
            [".create", "place_view", "create_callout", "view.rename"]
                .iter()
                .any(|w| c.contains(w))
        })
        .collect();
    assert_eq!(missing, Vec::<&str>::new(), "{when}");
    assert_eq!(tidy::lay_out(snapshot).0, Vec::new(), "{when}");
}

/// The name of the highest storey with walls of the first building, and the building.
fn top(snapshot: &Snapshot) -> (String, String) {
    let building = spatial::buildings(snapshot).remove(0);
    let storey = spatial::storeys(snapshot, building.id)
        .into_iter()
        .rfind(|s| !spatial::walls(snapshot, s.storey.id).is_empty())
        .unwrap()
        .storey;
    (storey.id.to_string(), building.id.to_string())
}

fn stays_in_order(text: &str) {
    let registry = archbuilder_commands::registry().unwrap();
    let mut now = generated(&registry, text);
    in_order(&now, "as generated");
    let (highest, building) = top(&now);
    now = edited(&registry, &now, "add_storey", json!({"copy_of": highest}));
    in_order(&now, "after add_storey");
    now = edited(
        &registry,
        &now,
        "extend_building",
        json!({"side": "east", "distance": 6.0, "building": building}),
    );
    in_order(&now, "after extend_building");
    let (highest, _) = top(&now);
    now = edited(&registry, &now, "remove_storey", json!({"storey": highest}));
    in_order(&now, "after remove_storey");
}

#[test]
fn the_drawings_of_a_house_stay_in_order_through_edits() {
    stays_in_order("Bahçeli iki katlı 3 yatak odalı ev");
}

#[test]
fn the_drawings_of_an_apartment_block_stay_in_order_through_edits() {
    stays_in_order("2 katlı 4 daireli apartman");
}
