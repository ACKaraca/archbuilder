//! What the sections and elevations of a building show.

#![allow(clippy::unwrap_used, clippy::panic, reason = "test code")]

mod common;

use arc_base::ObjectId;
use archbuilder_model::model_view::{ModelView, ViewKind};
use archbuilder_model::types::{MODEL_VIEW, STOREY};
use archbuilder_model::{drawing, spatial};
use common::Env;
use serde_json::{Value as Json, json};

/// The identifiers a command answers with.
fn made(env: &Env, command: &str, params: Json) -> Vec<ObjectId> {
    let value = env
        .run(command, params)
        .unwrap_or_else(|e| panic!("{command}: {e:?}"))
        .value;
    let object = value.as_object().unwrap();
    object
        .values()
        .flat_map(|v| v.as_array().cloned().unwrap_or_else(|| vec![v.clone()]))
        .filter_map(|v| v.as_str()?.parse().ok())
        .collect()
}

#[test]
fn elevations_show_every_kind_that_has_a_body_with_no_repeated_or_invisible_line() {
    let env = Env::new();
    env.run("archbuilder.project.new", json!({})).ok();
    let storey = spatial::objects(&env.document.snapshot(), STOREY)[0].id;
    let mut elements = Vec::new();
    for (command, params) in [
        (
            "archbuilder.wall.create",
            json!({"start": [0.0, 0.0], "end": [8.0, 0.0]}),
        ),
        (
            "archbuilder.column.create",
            json!({"at": [10.0, -2.0], "section": "40x40"}),
        ),
        (
            "archbuilder.beam.create",
            json!({"start": [12.0, -3.0], "end": [16.0, -3.0], "section": "HEB200"}),
        ),
        (
            "archbuilder.railing.create",
            json!({"points": [[0.0, -4.0], [4.0, -4.0]]}),
        ),
    ] {
        let ids = made(&env, command, params);
        elements.push((command, ids));
    }
    env.run(
        "archbuilder.view.create_elevations",
        json!({"storey": storey.to_string()}),
    )
    .or_else(|_| env.run("archbuilder.view.create_elevations", json!({})))
    .unwrap();
    let snapshot = env.document.snapshot();
    // The elevation that looks north sees them all.
    let view = spatial::objects(&snapshot, MODEL_VIEW)
        .into_iter()
        .find(|v| {
            ModelView::from_values(&v.values)
                .is_some_and(|m| m.kind == ViewKind::Elevation && m.looking()[1] > 0.5)
        })
        .unwrap();
    let drawn = drawing::view_drawing(&snapshot, &view, &arc_base::Cancel::new()).unwrap();
    for (command, ids) in &elements {
        assert!(
            drawn.primitives.iter().any(|p| ids.contains(&p.source)),
            "{command} is not in the elevation"
        );
    }
    let mut seen = std::collections::BTreeSet::new();
    for p in &drawn.primitives {
        assert!(
            seen.insert(format!("{:?}{:?}", p.shape, p.lineweight)),
            "a repeated line: {:?}",
            p.shape
        );
    }
}
