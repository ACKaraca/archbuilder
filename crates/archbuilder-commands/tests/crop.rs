//! Cropped plans, callouts, dependent views and interior elevations through the registry.

#![allow(clippy::unwrap_used, clippy::panic, reason = "test code")]

mod common;

use arc_base::ObjectId;
use archbuilder_commands::crop as commands;
use archbuilder_model::model_view::{ModelView, ViewKind};
use archbuilder_model::plan::{self, Filter};
use archbuilder_model::types::{GRID, MODEL_VIEW, PLAN_VIEW, ROOM, STOREY};
use archbuilder_model::{annotation, crop, drawing, spatial, view};
use common::Env;
use serde_json::{Value as Json, json};

fn storey(env: &Env) -> ObjectId {
    spatial::objects(&env.snapshot(), STOREY)[0].id
}

fn wall(env: &Env, start: [f64; 2], end: [f64; 2]) -> ObjectId {
    let made = env
        .run(
            "archbuilder.wall.create",
            json!({"storey": storey(env).to_string(), "start": start, "end": end}),
        )
        .unwrap()
        .value;
    id_of(&made, "wall")
}

fn id_of(value: &Json, field: &str) -> ObjectId {
    value[field].as_str().unwrap().parse().unwrap()
}

fn undo(env: &Env) {
    assert!(env.document.undo().wait().unwrap().value);
}

fn drawn(env: &Env, view: arc_base::ObjectId, element: arc_base::ObjectId) -> usize {
    let snapshot = env.document.snapshot();
    let object = spatial::get(&snapshot, view).unwrap();
    plan::build(
        &snapshot,
        &object,
        &Filter::default(),
        &arc_base::Cancel::new(),
    )
    .unwrap()
    .results()
    .into_iter()
    .map(|r| r.primitives_of(element).len())
    .sum()
}

#[test]
fn a_crop_hides_what_lies_outside_it_and_a_callout_and_a_dependent_view_follow() {
    let env = Env::new();
    let storey = storey(&env);
    let near = wall(&env, [0.0, 0.0], [4.0, 0.0]);
    let far = wall(&env, [20.0, 0.0], [24.0, 0.0]);
    let primary = view::of_storey(&env.document.snapshot(), storey)[0].id;
    assert!(drawn(&env, primary, far) > 0);

    env.run(
        commands::VIEW_SET_CROP,
        json!({ "view": primary.to_string(), "from": [-1.0, -2.0], "to": [6.0, 2.0] }),
    )
    .unwrap();
    assert!(drawn(&env, primary, near) > 0);
    assert_eq!(drawn(&env, primary, far), 0);
    undo(&env);
    assert!(drawn(&env, primary, far) > 0);

    // A crop needs two corners apart, or elements.
    for bad in [
        json!({ "view": primary.to_string(), "from": [0.0, 0.0], "to": [0.0, 5.0] }),
        json!({ "view": primary.to_string() }),
    ] {
        assert!(env.run(commands::VIEW_SET_CROP, bad).is_err());
    }
    // Fitted to an element, with the margin around it.
    env.run(
        commands::VIEW_SET_CROP,
        json!({ "view": primary.to_string(), "elements": [far.to_string()], "margin": 1.0 }),
    )
    .unwrap();
    assert_eq!(drawn(&env, primary, near), 0);
    assert!(drawn(&env, primary, far) > 0);
    env.run(
        commands::VIEW_SET_CROP,
        json!({ "view": primary.to_string(), "remove": true }),
    )
    .unwrap();

    let callout = env
        .run(
            commands::VIEW_CREATE_CALLOUT,
            json!({ "view": primary.to_string(), "from": [-1.0, -2.0], "to": [6.0, 2.0] }),
        )
        .unwrap();
    let callout = id_of(&callout.value, "view");
    let snapshot = env.document.snapshot();
    let object = spatial::get(&snapshot, callout).unwrap();
    assert_eq!(view::settings_of(&snapshot, &object).unwrap().scale, 50.0);
    // The primary plan marks and names the callout.
    assert!(drawn(&env, primary, callout) > 0);
    assert!(
        annotation::drawing(&snapshot, primary, '.')
            .texts
            .iter()
            .any(|t| t.annotation == callout)
    );
    assert_eq!(drawn(&env, callout, far), 0);

    let dependent = env
        .run(
            commands::VIEW_CREATE_DEPENDENT,
            json!({ "view": primary.to_string(), "from": [18.0, -2.0], "to": [26.0, 2.0] }),
        )
        .unwrap();
    let dependent = id_of(&dependent.value, "view");
    env.run(
        "archbuilder.view.set",
        json!({ "view": primary.to_string(), "field": "scale", "value": 200.0 }),
    )
    .unwrap();
    let snapshot = env.document.snapshot();
    let object = spatial::get(&snapshot, dependent).unwrap();
    assert!(crop::is_dependent(&object.values));
    assert_eq!(view::settings_of(&snapshot, &object).unwrap().scale, 200.0);
    assert_eq!(drawn(&env, dependent, near), 0);
    // A dependent view of a dependent view is refused.
    assert!(
        env.run(
            commands::VIEW_CREATE_DEPENDENT,
            json!({ "view": dependent.to_string() }),
        )
        .is_err()
    );
    assert_eq!(spatial::children(&snapshot, PLAN_VIEW, storey).len(), 3);
}

#[test]
fn interior_elevations_stand_inside_an_enclosed_room() {
    let env = Env::new();
    let storey = storey(&env);
    for (a, b) in [
        ([0.0, 0.0], [6.0, 0.0]),
        ([6.0, 0.0], [6.0, 4.0]),
        ([6.0, 4.0], [0.0, 4.0]),
        ([0.0, 4.0], [0.0, 0.0]),
    ] {
        wall(&env, a, b);
    }
    env.run("archbuilder.room.place", json!({ "points": [[3.0, 2.0]] }))
        .unwrap();
    let room = spatial::children(&env.document.snapshot(), ROOM, storey)[0].id;
    env.run(
        commands::VIEW_CREATE_INTERIOR,
        json!({ "room": room.to_string() }),
    )
    .unwrap();
    // Asked again, the same four elevations are kept.
    env.run(
        commands::VIEW_CREATE_INTERIOR,
        json!({ "room": room.to_string() }),
    )
    .unwrap();
    let snapshot = env.document.snapshot();
    let made: Vec<ModelView> = spatial::objects(&snapshot, MODEL_VIEW)
        .iter()
        .filter_map(|o| ModelView::from_values(&o.values))
        .collect();
    assert_eq!(made.len(), 4);
    for elevation in &made {
        assert_eq!(elevation.kind, ViewKind::Elevation);
        let (a, b) = elevation.line.unwrap();
        for p in [a, b] {
            assert!((0.0..=6.0).contains(&p[0]) && (0.0..=4.0).contains(&p[1]));
        }
        // Each looks from the middle of the room at a wall.
        let look = elevation.looking();
        let mid = [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
        let reach = [
            mid[0] + look[0] * elevation.depth,
            mid[1] + look[1] * elevation.depth,
        ];
        assert!(!(0.1..=5.9).contains(&reach[0]) || !(0.1..=3.9).contains(&reach[1]));
    }
    undo(&env);
    assert!(spatial::objects(&env.document.snapshot(), MODEL_VIEW).is_empty());
}

#[test]
fn a_plan_drawing_has_its_grids_with_bubbles_cut_at_the_crop() {
    let env = Env::new();
    let storey = storey(&env);
    wall(&env, [0.0, 0.0], [4.0, 0.0]);
    env.run(
        "archbuilder.grid.create",
        json!({"start": [-5.0, 1.0], "end": [30.0, 1.0]}),
    )
    .unwrap();
    let grid = spatial::objects(&env.snapshot(), GRID)[0].id;
    let primary = view::of_storey(&env.snapshot(), storey)[0].id;
    let width = || {
        let snapshot = env.snapshot();
        let object = spatial::get(&snapshot, primary).unwrap();
        let drawing = drawing::view_drawing(&snapshot, &object, &arc_base::Cancel::new()).unwrap();
        assert!(drawing.texts.iter().any(|t| t.source == grid));
        let (lo, hi) = drawing.bounds().unwrap();
        hi[0] - lo[0]
    };
    assert!(width() > 35.0);
    env.run(
        commands::VIEW_SET_CROP,
        json!({ "view": primary.to_string(), "from": [-1.0, -2.0], "to": [6.0, 2.0] }),
    )
    .unwrap();
    // Cut at the crop, a bubble beyond each side of it.
    assert!(width() < 10.0);
}

#[test]
fn a_drafting_view_holds_detail_items_and_a_mask_prints_as_paper() {
    let env = Env::new();
    wall(&env, [0.0, 0.0], [4.0, 0.0]);
    let made = env
        .run("archbuilder.view.create_drafting", json!({}))
        .unwrap();
    let view = id_of(&made.value, "view");
    let points = json!([[0.0, 0.0], [1.0, 0.0], [1.0, 0.5], [0.0, 0.5]]);
    let item = |command: &str, params: Json| {
        let made = env.run(command, params).unwrap();
        id_of(&made.value, "annotation")
    };
    let v = view.to_string();
    let region = item(
        "archbuilder.detail.region",
        json!({"view": v, "points": points, "pattern": "cross"}),
    );
    let mask = item(
        "archbuilder.detail.mask",
        json!({"view": v, "points": points}),
    );
    let insulation = item(
        "archbuilder.detail.insulation",
        json!({"view": v, "points": [[0.0, 1.0], [2.0, 1.0]]}),
    );
    item(
        "archbuilder.detail.break_line",
        json!({"view": v, "points": [[0.0, 2.0], [2.0, 2.0]]}),
    );
    let snapshot = env.snapshot();
    let drawn = annotation::drawing(&snapshot, view, '.');
    let strokes = |id| drawn.strokes.iter().filter(|s| s.annotation == id).count();
    // The boundary and the hatch lines of both directions; the mask has its boundary only.
    assert!(strokes(region) > strokes(mask) + 10);
    assert!(strokes(insulation) > 0);
    assert!(
        drawn
            .fills
            .iter()
            .any(|f| f.annotation == mask && f.background == Some(1.0))
    );
    // No model in a drafting view.
    let object = spatial::get(&snapshot, view).unwrap();
    let drawing = drawing::view_drawing(&snapshot, &object, &arc_base::Cancel::new()).unwrap();
    assert!(drawing.primitives.is_empty());

    env.run(
        "archbuilder.annotation.set",
        json!({"annotation": mask.to_string(), "shift": [1.0, 0.0]}),
    )
    .unwrap();
    undo(&env);
    for bad in [
        json!({"view": v, "points": [[0.0, 0.0], [1.0, 0.0]]}),
        json!({"view": v, "points": points, "pattern": "dots"}),
    ] {
        assert!(env.run("archbuilder.detail.region", bad).is_err());
    }
}

#[test]
fn reveal_draws_what_the_view_hides() {
    let env = Env::new();
    let w = wall(&env, [0.0, 0.0], [4.0, 0.0]);
    let snapshot = env.snapshot();
    let view = spatial::objects(&snapshot, PLAN_VIEW)[0].id;
    env.run(
        archbuilder_commands::view::VIEW_HIDE,
        json!({"view": view.to_string(), "objects": [w.to_string()]}),
    )
    .unwrap();
    let snapshot = env.snapshot();
    let object = spatial::get(&snapshot, view).unwrap();
    let count = |filter: &plan::Filter| {
        let built = plan::build(&snapshot, &object, filter, &arc_base::Cancel::new()).unwrap();
        built.primitives_of(w).len()
    };
    let hidden = count(&plan::Filter::default());
    let revealed = count(&plan::Filter {
        reveal: Some(std::collections::BTreeSet::new()),
        ..plan::Filter::default()
    });
    assert!(revealed > hidden, "{revealed} {hidden}");
}

#[test]
fn degenerate_details_are_refused_and_a_closing_click_is_not_a_corner() {
    let env = Env::new();
    let line = json!({"points": [[0.0, 0.0], [0.0, 0.0]]});
    let refused = env.run("archbuilder.detail.line", line).unwrap_err();
    assert_eq!(refused.code(), "ab.cmd.detail_points_coincide");
    let bowtie = json!({"points": [[0.0, 0.0], [1.0, 1.0], [1.0, 0.0], [0.0, 1.0]]});
    let refused = env.run("archbuilder.detail.region", bowtie).unwrap_err();
    assert_eq!(refused.code(), "ab.cmd.detail_self_crossing");
    let closed = json!({"points": [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 0.0]]});
    env.run("archbuilder.detail.region", closed).unwrap();
}

#[test]
fn a_wall_legend_names_the_types_in_use() {
    let env = Env::new();
    wall(&env, [0.0, 0.0], [4.0, 0.0]);
    let view = spatial::objects(&env.snapshot(), PLAN_VIEW)[0].id;
    let made = env
        .run(
            "archbuilder.detail.wall_legend",
            json!({"view": view.to_string(), "points": [[0.0, -2.0]]}),
        )
        .unwrap();
    let legend = id_of(&made.value, "annotation");
    let drawn = annotation::drawing(&env.snapshot(), view, '.');
    let rows: Vec<_> = drawn
        .texts
        .iter()
        .filter(|t| t.annotation == legend)
        .collect();
    assert_eq!(rows.len(), 1, "one type is used");
    assert!(rows[0].text.ends_with(" mm)"), "{}", rows[0].text);
    assert!(drawn.strokes.iter().any(|s| s.annotation == legend));
}

#[test]
fn one_element_takes_its_own_color_in_one_view_and_loses_it_again() {
    let env = Env::new();
    let w = wall(&env, [0.0, 0.0], [4.0, 0.0]);
    let view = spatial::objects(&env.snapshot(), PLAN_VIEW)[0].id;
    let red = json!({"view": view.to_string(), "elements": [w.to_string()], "color": "#cc0000"});
    env.run("archbuilder.view.override_elements", red).unwrap();
    let count = || {
        let snapshot = env.snapshot();
        let object = spatial::get(&snapshot, view).unwrap();
        archbuilder_model::graphics::read_elements(&object.values).len()
    };
    assert_eq!(count(), 1);
    let none = json!({"view": view.to_string(), "clear": true});
    env.run("archbuilder.view.override_elements", none).unwrap();
    assert_eq!(count(), 0);
    undo(&env);
    assert_eq!(count(), 1);
    let nothing = json!({"view": view.to_string(), "elements": [w.to_string()]});
    assert!(
        env.run("archbuilder.view.override_elements", nothing)
            .is_err()
    );
}
