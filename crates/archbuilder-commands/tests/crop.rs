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
fn a_component_stands_once_or_repeats_along_a_path() {
    let env = Env::new();
    wall(&env, [0.0, 0.0], [4.0, 0.0]);
    let made = env
        .run("archbuilder.view.create_drafting", json!({}))
        .unwrap();
    let view = id_of(&made.value, "view");
    let make = |params: Json| env.run("archbuilder.detail.component", params);
    let v = view.to_string();
    let beam = id_of(
        &make(json!({"view": v, "points": [[0.0, 0.0]], "shape": "i_section", "size": 0.3}))
            .unwrap()
            .value,
        "annotation",
    );
    let bars = id_of(
        &make(json!({"view": v, "points": [[1.0, 0.0], [2.0, 0.0]], "shape": "rebar", "spacing": 0.2}))
            .unwrap()
            .value,
        "annotation",
    );
    let fills = |id| {
        let drawn = annotation::drawing(&env.snapshot(), view, '.');
        drawn
            .fills
            .into_iter()
            .filter(|f| f.annotation == id)
            .count()
    };
    assert_eq!((fills(beam), fills(bars)), (1, 6));
    let set = |params: Json| env.run("archbuilder.annotation.set", params);
    let bars = bars.to_string();
    set(json!({"annotation": bars, "wrap": 0.1, "text": "bolt"})).unwrap();
    assert_eq!(fills(bars.parse().unwrap()), 11 * 3);
    assert!(set(json!({"annotation": bars, "text": "nothing"})).is_err());
    assert!(set(json!({"annotation": bars, "offset": 0.0})).is_err());
    assert!(make(json!({"view": v, "points": [[0.0, 0.0]], "shape": "x"})).is_err());
    let two = json!([[0.0, 0.0], [1.0, 0.0]]);
    assert!(make(json!({"view": v, "points": two, "repeat": false})).is_err());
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

/// The box of what the section `view` draws of `element`, along the line.
fn along(env: &Env, view: ObjectId, element: ObjectId) -> Option<(f64, f64)> {
    let snapshot = env.document.snapshot();
    let object = spatial::get(&snapshot, view).unwrap();
    let drawn = plan::build_vertical(
        &snapshot,
        &object,
        &Filter::default(),
        &arc_base::Cancel::new(),
    )
    .unwrap();
    assert!(drawn.diagnostics.is_empty(), "{:?}", drawn.diagnostics);
    drawn
        .primitives_of(element)
        .into_iter()
        .filter_map(|k| match &drawn.list.primitives[k].shape {
            arc_draft::display::Shape::Stroke { curve, .. } => curve.bounding_box(),
            _ => None,
        })
        .map(|b| (b.min().x, b.max().x))
        .reduce(|a, b| (a.0.min(b.0), a.1.max(b.1)))
}

#[test]
fn a_stepped_section_cuts_each_stretch_at_its_own_line() {
    let env = Env::new();
    // Two walls along the cut: the first stretch runs in front of both, the second between them.
    let near = wall(&env, [0.0, 2.0], [10.0, 2.0]);
    let far = wall(&env, [0.0, 6.0], [10.0, 6.0]);
    let made = env
        .run(
            "archbuilder.view.create_stepped_section",
            json!({"points": [[0.0, 0.0], [4.0, 0.0], [4.1, 4.0], [10.0, 4.2]]}),
        )
        .unwrap();
    let view = id_of(&made.value, "view");
    let snapshot = env.snapshot();
    let object = spatial::get(&snapshot, view).unwrap();
    let settings = ModelView::from_values(&object.values).unwrap();
    assert_eq!(settings.line, Some(([0.0, 0.0], [10.0, 0.0])));
    assert_eq!(settings.steps, vec![(4.0, 4.0)]);
    assert_eq!(settings.path().len(), 4);

    let (a, b) = along(&env, view, near).unwrap();
    assert!(a.abs() < 0.3 && (b - 4.0).abs() < 1.0e-6, "{a} {b}");
    // The far wall is seen past the step, where the near one lies in front of the cut.
    let (_, b) = along(&env, view, far).unwrap();
    assert!((b - 10.0).abs() < 0.3, "{b}");

    // The view and its steps are one undo step.
    undo(&env);
    assert!(spatial::get(&env.snapshot(), view).is_none());
    for bad in [
        json!([[0.0, 0.0], [4.0, 0.0], [2.0, 0.0]]),
        json!([[0.0, 0.0], [4.0, 0.0], [4.0, 30.0], [9.0, 30.0]]),
    ] {
        assert!(
            env.run(
                "archbuilder.view.create_stepped_section",
                json!({ "points": bad })
            )
            .is_err()
        );
    }
}

#[test]
fn a_plan_region_cuts_its_part_of_the_plan_at_its_own_height() {
    let env = Env::new();
    let w = wall(&env, [0.0, 0.0], [10.0, 0.0]);
    env.run(
        "archbuilder.window.place",
        json!({"wall": w.to_string(), "distance": 7.0, "width": 1.0, "height": 0.5, "sill": 2.0}),
    )
    .unwrap();
    let storey = storey(&env);
    let view = view::of_storey(&env.snapshot(), storey)[0].id;
    let cut_area = || {
        let snapshot = env.snapshot();
        let object = spatial::get(&snapshot, view).unwrap();
        let built = plan::build(
            &snapshot,
            &object,
            &Filter::default(),
            &arc_base::Cancel::new(),
        )
        .unwrap();
        assert!(built.diagnostics().is_empty());
        built
            .geometry
            .list
            .primitives
            .iter()
            .filter_map(|p| match &p.shape {
                arc_draft::display::Shape::Region(r) => Some(
                    r.parts()
                        .iter()
                        .map(|part| {
                            part.outer().signed_area().abs()
                                - part
                                    .holes()
                                    .iter()
                                    .map(|h| h.signed_area().abs())
                                    .sum::<f64>()
                        })
                        .sum::<f64>(),
                ),
                _ => None,
            })
            .sum::<f64>()
    };
    let whole = cut_area();
    let made = env
        .run(
            "archbuilder.view.plan_region",
            json!({"view": view.to_string(), "cut": 2.2,
                   "points": [[5.0, -2.0], [9.0, -2.0], [9.0, 2.0], [5.0, 2.0]]}),
        )
        .unwrap();
    let region = id_of(&made.value, "annotation");
    let opened = cut_area();
    assert!(opened < whole - 0.05, "{opened} {whole}");
    // Back under the window, the region cuts what the view cuts.
    env.run(
        "archbuilder.annotation.set",
        json!({"annotation": region.to_string(), "offset": 1.2}),
    )
    .unwrap();
    assert!((cut_area() - whole).abs() < 1.0e-6);
    // Its outline is seen in the window and never printed.
    let drawing = annotation::drawing(&env.snapshot(), view, '.');
    assert!(!drawing.strokes.is_empty());
    assert!(annotation::primitives(&drawing).is_empty());
}

#[test]
fn a_matchline_shows_in_the_views_on_both_sides_of_it() {
    let env = Env::new();
    wall(&env, [0.0, 0.0], [20.0, 0.0]);
    let primary = view::of_storey(&env.snapshot(), storey(&env))[0].id;
    env.run(
        "archbuilder.view.matchline",
        json!({"view": primary.to_string(), "points": [[10.0, -50.0], [10.0, 50.0]]}),
    )
    .unwrap();
    let made = env
        .run(
            commands::VIEW_CREATE_DEPENDENT,
            json!({"view": primary.to_string(), "from": [0.0, -5.0], "to": [10.0, 5.0]}),
        )
        .unwrap();
    let left = id_of(&made.value, "view");
    let drawing = annotation::drawing(&env.snapshot(), left, '.');
    assert!(!drawing.strokes.is_empty());
    // Only its part inside the crop, with the text in the middle of it.
    for stroke in &drawing.strokes {
        let b = stroke.curve.bounding_box().unwrap();
        assert!(b.min().y >= -5.0 - 1.0e-9 && b.max().y <= 5.0 + 1.0e-9);
    }
    assert_eq!(drawing.texts.len(), 1);
    assert_eq!(drawing.texts[0].text, "Matchline");
    assert!(drawing.texts[0].at[1].abs() < 1.0e-6);
}
