//! What the sections and elevations of a building show.

#![allow(clippy::unwrap_used, clippy::panic, reason = "test code")]

mod common;

use arc_base::ObjectId;
use archbuilder_model::model_view::{ModelView, ViewKind};
use archbuilder_model::types::{self, MODEL_VIEW, STOREY};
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

#[test]
#[allow(clippy::too_many_lines, reason = "one story in one section")]
fn a_section_takes_dimensions_notes_tags_and_spot_elevations_that_follow_the_model() {
    use archbuilder_model::annotation;
    let env = Env::new();
    env.run("archbuilder.project.new", json!({})).ok();
    let storey = spatial::objects(&env.document.snapshot(), STOREY)[0].id;
    let only = |key: &str| spatial::objects(&env.document.snapshot(), key)[0].id;
    made(
        &env,
        "archbuilder.wall.create",
        json!({"start": [0.0, 0.0], "end": [8.0, 0.0]}),
    );
    let wall = only(types::WALL);
    made(
        &env,
        "archbuilder.window.place",
        json!({"wall": wall.to_string(), "distance": 4.0}),
    );
    let window = only(types::WINDOW);
    made(
        &env,
        "archbuilder.view.create_section",
        json!({"start": [0.0, -3.0], "end": [8.0, -3.0]}),
    );
    let section = only(MODEL_VIEW).to_string();
    let level = |env: &Env| {
        let snapshot = env.document.snapshot();
        let building = spatial::get(&snapshot, storey)
            .unwrap()
            .header
            .owner
            .unwrap();
        spatial::levels(&snapshot, building)[0].id
    };
    let level = level(&env);
    // Level to sill and sill to head.
    made(
        &env,
        "archbuilder.annotation.dimension",
        json!({"view": section, "style": "linear", "rotation": std::f64::consts::FRAC_PI_2,
               "anchors": [{"role": "level", "object": level.to_string(), "at": [2.0, 0.0]},
                           {"role": "sill", "object": window.to_string()},
                           {"role": "head", "object": window.to_string()}]}),
    );
    let dimension = only(types::ANNOTATION);
    made(
        &env,
        "archbuilder.annotation.text",
        json!({"view": section, "text": "Parapet", "at": [1.0, 4.0]}),
    );
    made(
        &env,
        "archbuilder.annotation.tag",
        json!({"view": section, "element": window.to_string()}),
    );
    made(
        &env,
        "archbuilder.annotation.spot_elevation",
        json!({"view": section, "point": {"role": "head", "object": window.to_string()}}),
    );
    let view: ObjectId = section.parse().unwrap();
    let snapshot = env.document.snapshot();
    let drawn = annotation::drawing(&snapshot, view, '.');
    let texts: Vec<&str> = drawn.texts.iter().map(|t| t.text.as_str()).collect();
    let (low, high) = annotation::side_extent(&snapshot, view, window).unwrap();
    assert!(low[1] > 0.0 && high[1] > low[1], "{low:?} {high:?}");
    assert!(texts.contains(&"Parapet"), "{texts:?}");
    assert!(texts.iter().any(|t| t.starts_with('+')), "{texts:?}");
    let entry = annotation::of_view(&snapshot, view)
        .into_iter()
        .find(|e| e.id == dimension)
        .unwrap();
    let values = annotation::measured(&snapshot, &entry.annotation);
    assert!((values[0] - low[1]).abs() < 1e-6 && (values[1] - (high[1] - low[1])).abs() < 1e-6);
    // The snap the window and a click there take.
    assert_eq!(
        annotation::side_snap(
            &snapshot,
            view,
            [(low[0] + high[0]) / 2.0, high[1] + 0.02],
            0.1
        )
        .object,
        Some(window)
    );
    assert_eq!(
        annotation::side_element(
            &snapshot,
            view,
            [(low[0] + high[0]) / 2.0, (low[1] + high[1]) / 2.0]
        ),
        Some(window)
    );
    // A raised sill is measured again.
    env.run(
        "archbuilder.property.set",
        json!({"objects": [window.to_string()], "field": "sill", "value": low[1] + 0.2}),
    )
    .unwrap();
    let after = annotation::measured(&env.document.snapshot(), &entry.annotation);
    assert!((after[0] - values[0] - 0.2).abs() < 1e-3, "{after:?}");
    assert!(env.document.undo().wait().unwrap().value);
    // A plan role has no meaning in a section.
    let params = json!({"view": section, "anchors": [{"role": "start", "object": wall.to_string()},
        {"role": "free", "at": [0.0, 0.0]}]});
    assert!(env.run("archbuilder.annotation.dimension", params).is_err());
}

#[test]
fn a_section_takes_detail_items_and_a_move_goes_up() {
    let env = Env::new();
    let run = |id: &str, p: Json| env.run(id, p).unwrap().value;
    let c = [[0.0, 0.0], [6.0, 0.0], [6.0, 4.0], [0.0, 4.0]];
    let wall = run(
        "archbuilder.wall.create",
        json!({"start": c[0], "end": c[1], "height": 3.0}),
    )["wall"]
        .clone();
    let floor = run("archbuilder.floor.create", json!({"points": c}))["floor"].clone();
    run(
        "archbuilder.modify.move",
        json!({"objects": [floor, wall], "displacement": [0.0, 0.0], "up": 0.4}),
    );
    let snapshot = env.document.snapshot();
    let object = |id: &Json| spatial::get(&snapshot, id.as_str().unwrap().parse().unwrap());
    let top = archbuilder_model::floor::Derived::of(&snapshot, &object(&floor).unwrap()).unwrap();
    assert!((top.top - 0.4).abs() < 1e-9);
    let raised = archbuilder_model::wall::Wall::of(&snapshot, &object(&wall).unwrap()).unwrap();
    assert!((raised.base_offset - 0.4).abs() < 1e-9 && (raised.height - 3.0).abs() < 1e-9);
    // A copy has its own place and cannot be asked to go up.
    assert!(
        env.run(
            "archbuilder.modify.copy",
            json!({"objects": [floor], "displacement": [1.0, 0.0], "up": 0.4}),
        )
        .is_err()
    );

    let section = run(
        "archbuilder.view.create_section",
        json!({"start": [3.0, -1.0], "end": [3.0, 5.0]}),
    )["view"]
        .clone();
    let lines = || {
        let id = section.as_str().unwrap().parse().unwrap();
        let drawing = archbuilder_model::annotation::drawing(&env.document.snapshot(), id, '.');
        archbuilder_model::annotation::primitives(&drawing).len()
    };
    let before = lines();
    let shapes = [
        ("archbuilder.detail.line", json!([[1.0, 1.0], [2.0, 2.0]])),
        (
            "archbuilder.detail.region",
            json!([[1.0, 0.0], [2.0, 0.0], [2.0, 1.0]]),
        ),
        ("archbuilder.detail.component", json!([[1.5, 0.5]])),
    ];
    for (command, points) in shapes {
        run(command, json!({"view": section, "points": points}));
    }
    assert!(lines() >= before + 3);
    // Only a plan has regions of its own.
    assert!(
        env.run(
            "archbuilder.view.plan_region",
            json!({"view": section, "points": [[1.0, 0.0], [2.0, 0.0], [2.0, 1.0]]}),
        )
        .is_err()
    );
}
