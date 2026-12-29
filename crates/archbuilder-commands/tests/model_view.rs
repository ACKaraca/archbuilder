//! Model views other than plans: saved 3D views (camera, section box), sections and elevations,
//! their drawings, their markers in plan views and undo.

#![allow(clippy::unwrap_used, clippy::panic, reason = "test code")]

use std::sync::Arc;

use arc_base::{Cancel, ObjectId};
use arc_command::{Invocation, Invoker, Outcome, Permission, Session, Surface};
use arc_doc::graph::Evaluators;
use arc_doc::{Document, DocumentConfig, Snapshot};
use arc_view::VisibilityClass;
use archbuilder_model::model_view::{ModelView, ViewKind};
use archbuilder_model::plan::{self, Filter};
use archbuilder_model::spatial;
use archbuilder_model::types::MODEL_VIEW;
use serde_json::{Value as Json, json};

static SEEDS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(19_000);

struct Env {
    seed: u64,
    document: Document,
    session: Session,
    registry: arc_command::Registry,
}

impl Env {
    fn new() -> Self {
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
        let env = Self {
            seed: SEEDS.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
            document,
            session: Session::new(Surface::Ui, [Permission::Read, Permission::Edit]),
            registry: archbuilder_commands::registry().unwrap(),
        };
        env.run("archbuilder.project.new", json!({})).unwrap();
        env
    }

    fn run(&self, command: &str, params: Json) -> arc_base::Result<Outcome> {
        let invocation = Invocation {
            seed: self.seed,
            ..Invocation::new(command, params)
        };
        Invoker::new(&self.registry).invoke(&self.document, &self.session, invocation)
    }

    fn id(&self, command: &str, params: Json, key: &str) -> ObjectId {
        self.run(command, params).unwrap().value[key]
            .as_str()
            .unwrap()
            .parse()
            .unwrap()
    }

    fn settings(&self, id: ObjectId) -> ModelView {
        archbuilder_model::model_view::settings(&self.document.snapshot(), id).unwrap()
    }

    fn undo(&self) {
        assert!(self.document.undo().wait().unwrap().value);
    }

    /// A closed room of four walls, 6 by 4 meters, on the ground storey.
    fn room(&self) -> Vec<ObjectId> {
        let s = self.document.snapshot();
        let ground = spatial::storeys(&s, spatial::buildings(&s)[0].id)[0]
            .storey
            .id
            .to_string();
        [
            ([0.0, 0.0], [6.0, 0.0]),
            ([6.0, 0.0], [6.0, 4.0]),
            ([6.0, 4.0], [0.0, 4.0]),
            ([0.0, 4.0], [0.0, 0.0]),
        ]
        .into_iter()
        .map(|(a, b)| {
            self.id(
                "archbuilder.wall.create",
                json!({"start": a, "end": b, "storey": ground}),
                "wall",
            )
        })
        .collect()
    }
}

#[test]
fn a_3d_view_keeps_its_camera_and_section_box_with_undo() {
    let env = Env::new();
    env.room();
    let view = env.id(
        "archbuilder.view.create_3d",
        json!({"eye": [20.0, -15.0, 10.0], "target": [3.0, 2.0, 1.0], "perspective": false}),
        "view",
    );
    let made = env.settings(view);
    assert_eq!(made.kind, ViewKind::ThreeD);
    assert_eq!(made.name, "3D View 1");
    let camera = made.camera.unwrap();
    assert!(!camera.perspective && camera.eye == [20.0, -15.0, 10.0]);

    env.run(
        "archbuilder.view.set_camera",
        json!({"view": view.to_string(), "eye": [0.0, -30.0, 5.0], "target": [0.0, 0.0, 0.0]}),
    )
    .unwrap();
    assert_eq!(env.settings(view).camera.unwrap().eye, [0.0, -30.0, 5.0]);
    // A box switched on without corners takes the model's extent: the walls' outer faces.
    env.run(
        "archbuilder.view.set_section_box",
        json!({"view": view.to_string(), "on": true}),
    )
    .unwrap();
    let boxed = env.settings(view);
    let (lo, hi) = boxed.corners.unwrap();
    assert!(boxed.section_box);
    assert!(lo[0] < 0.0 && hi[0] > 6.0 && lo[1] < 0.0 && hi[1] > 4.0 && hi[2] > 2.0);
    // An inverted box is refused.
    assert!(
        env.run(
            "archbuilder.view.set_section_box",
            json!({"view": view.to_string(), "on": true, "min": [1.0, 1.0, 1.0], "max": [0.0, 2.0, 2.0]}),
        )
        .is_err()
    );
    env.undo();
    assert!(!env.settings(view).section_box);
    env.undo();
    assert_eq!(env.settings(view).camera.unwrap().eye, [20.0, -15.0, 10.0]);
    // A plan view's commands work on model views too.
    let copy = env.id(
        "archbuilder.view.duplicate",
        json!({"view": view.to_string()}),
        "view",
    );
    assert_eq!(env.settings(copy).name, "3D View 1 2");
    env.run("archbuilder.view.delete", json!({"view": copy.to_string()}))
        .unwrap();
    env.run("archbuilder.view.delete", json!({"view": view.to_string()}))
        .unwrap();
    assert!(spatial::objects(&env.document.snapshot(), MODEL_VIEW).is_empty());
}

/// A railing is a line on a plan and shows its bars from the side.
#[test]
fn an_elevation_draws_the_bars_of_a_railing() {
    let env = Env::new();
    env.room();
    let railing = env.id(
        "archbuilder.railing.create",
        json!({"points": [[1.0, -1.0], [3.0, -1.0]]}),
        "railing",
    );
    let view = env.id(
        "archbuilder.view.create_section",
        json!({"start": [0.0, -2.0], "end": [6.0, -2.0], "depth": 10.0}),
        "view",
    );
    let s = env.document.snapshot();
    let object = spatial::get(&s, view).unwrap();
    let drawing = archbuilder_model::drawing::view_drawing(&s, &object, &Cancel::new()).unwrap();
    let bars = drawing.primitives.iter().filter(|p| p.source == railing);
    assert!(bars.count() > 20);
}

#[test]
fn a_section_draws_a_line_and_a_head_per_level_and_a_bubble_per_crossed_grid() {
    use archbuilder_model::drawing::view_drawing;

    let env = Env::new();
    env.room();
    env.run("archbuilder.storey.add", json!({})).unwrap();
    // A grid the section crosses, one it does not reach.
    env.run(
        "archbuilder.grid.create",
        json!({"start": [3.0, -3.0], "end": [3.0, 8.0], "label": "B"}),
    )
    .unwrap();
    env.run(
        "archbuilder.grid.create",
        json!({"start": [30.0, -3.0], "end": [30.0, 8.0], "label": "Z"}),
    )
    .unwrap();
    let section = env.id(
        "archbuilder.view.create_section",
        json!({"start": [-1.0, 2.0], "end": [7.0, 2.0], "depth": 10.0}),
        "view",
    );
    let s = env.document.snapshot();
    let object = spatial::get(&s, section).unwrap();
    let drawing = view_drawing(&s, &object, &Cancel::new()).unwrap();
    let levels = spatial::levels(&s, object.header.owner.unwrap());
    assert!(levels.len() >= 2);
    let unit = spatial::unit_settings(&s);
    let heads: Vec<_> = drawing
        .texts
        .iter()
        .filter(|t| t.elevation.is_some())
        .collect();
    assert_eq!(heads.len(), 2 * levels.len(), "a head at each end");
    for level in &levels {
        let z = archbuilder_model::types::meters(
            &level.values,
            archbuilder_model::types::level::ELEVATION,
        )
        .unwrap();
        let name =
            archbuilder_model::types::text(&level.values, archbuilder_model::types::level::NAME)
                .unwrap();
        let ends: Vec<_> = heads.iter().filter(|t| t.source == level.id).collect();
        assert_eq!(ends.len(), 2);
        let (left, head) = (
            ends.iter().find(|t| t.right),
            ends.iter().find(|t| !t.right),
        );
        let (left, head) = (left.unwrap(), head.unwrap());
        assert!(left.at[0] < 0.0 && head.at[0] > 7.0, "one head at each end");
        assert_eq!(left.at[1], head.at[1]);
        assert_eq!(head.at[1] - 0.8 * 0.1, z, "the head sits at the level");
        assert_eq!(
            head.text(unit, '.'),
            archbuilder_model::section_datums::level_text(name, z, unit, '.')
        );
        // A line across the whole view at the level's elevation.
        let line = drawing.primitives.iter().find_map(|p| match &p.shape {
            arc_draft::display::Shape::Stroke { curve, .. } if p.source == level.id => curve
                .bounding_box()
                .filter(|b| b.max().y - b.min().y < 1e-9 && b.max().x - b.min().x > 8.0),
            _ => None,
        });
        assert!(
            line.is_some_and(|b| (b.min().y - z).abs() < 1e-9),
            "no line for {name}"
        );
    }
    // Only the crossed grid has a label above the view.
    let grids: Vec<&str> = drawing
        .texts
        .iter()
        .filter(|t| t.elevation.is_none())
        .map(|t| t.name.as_str())
        .collect();
    assert_eq!(grids, ["B"]);
    // The grid line is dash-dot: several short vertical strokes, no stroke as tall as the line.
    let grid = spatial::objects(&s, archbuilder_model::types::GRID)
        .into_iter()
        .find(|g| {
            archbuilder_model::datum::Grid::from_values(&g.values).is_some_and(|g| g.label == "B")
        })
        .unwrap();
    let pieces: Vec<_> = drawing
        .primitives
        .iter()
        .filter(|p| p.source == grid.id)
        .filter_map(|p| match &p.shape {
            arc_draft::display::Shape::Stroke { curve, .. } => curve.bounding_box(),
            _ => None,
        })
        .filter(|b| b.max().x - b.min().x < 1e-9 && b.max().y > b.min().y)
        .collect();
    assert!(pieces.len() >= 4, "{} pieces", pieces.len());
    let total = pieces.iter().map(|b| b.max().y - b.min().y).sum::<f64>();
    let tallest = pieces
        .iter()
        .map(|b| b.max().y - b.min().y)
        .fold(0.0, f64::max);
    assert!(tallest < total / 2.0, "a solid line: {tallest} of {total}");
}

#[test]
fn a_section_cuts_the_walls_it_crosses_and_shows_a_marker_in_plan() {
    let env = Env::new();
    let walls = env.room();
    // Across the room from south to north, looking west (left of the line).
    let section = env.id(
        "archbuilder.view.create_section",
        json!({"start": [3.0, -2.0], "end": [3.0, 6.0], "depth": 10.0}),
        "view",
    );
    let s = env.document.snapshot();
    let object = spatial::get(&s, section).unwrap();
    let drawing = plan::build_vertical(&s, &object, &Filter::default(), &Cancel::new()).unwrap();
    assert!(drawing.diagnostics.is_empty(), "{:?}", drawing.diagnostics);
    let cut: Vec<ObjectId> = drawing
        .links
        .iter()
        .filter(|l| l.class == VisibilityClass::Cut)
        .map(|l| l.source)
        .collect();
    // The south and north walls are cut; the west wall lies beyond; the east wall is behind the
    // viewer.
    assert!(
        cut.contains(&walls[0]) && cut.contains(&walls[2]),
        "{cut:?}"
    );
    assert!(
        drawing
            .links
            .iter()
            .any(|l| l.source == walls[3] && l.class != VisibilityClass::Cut)
    );
    assert!(drawing.links.iter().all(|l| l.source != walls[1]));
    // The drawing's y is the elevation: the walls stand from 0 up.
    let top = drawing
        .list
        .primitives
        .iter()
        .filter_map(|p| match &p.shape {
            arc_draft::display::Shape::Stroke { curve, .. } => curve.bounding_box(),
            _ => None,
        })
        .map(|b| b.max().y)
        .fold(f64::MIN, f64::max);
    assert!(top > 2.0 && top < 10.0, "{top}");
    // The plan view of the ground storey draws the section's marker.
    let ground = spatial::storeys(&s, spatial::buildings(&s)[0].id)[0]
        .storey
        .id;
    let view = archbuilder_model::view::of_storey(&s, ground)[0].clone();
    let built = plan::build(&s, &view, &Filter::default(), &Cancel::new()).unwrap();
    assert!(!built.primitives_of(section).is_empty());
    // A view hides a category: no wall is drawn.
    env.run(
        "archbuilder.view.set",
        json!({"view": section.to_string(), "field": "show_walls", "value": false}),
    )
    .unwrap();
    let s = env.document.snapshot();
    let object = spatial::get(&s, section).unwrap();
    let hidden = plan::build_vertical(&s, &object, &Filter::default(), &Cancel::new()).unwrap();
    assert!(hidden.links.iter().all(|l| !walls.contains(&l.source)));
    env.undo();
    env.undo();
    assert!(spatial::objects(&env.document.snapshot(), MODEL_VIEW).is_empty());
}

#[test]
fn a_building_gets_four_elevations_that_see_it_from_outside_in_one_step() {
    let env = Env::new();
    let walls = env.room();
    let made = env
        .run("archbuilder.view.create_elevations", json!({}))
        .unwrap();
    let views: Vec<ObjectId> = made.value["views"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap().parse().unwrap())
        .collect();
    assert_eq!(views.len(), 4);
    let names: Vec<String> = views.iter().map(|v| env.settings(*v).name).collect();
    assert_eq!(
        names,
        [
            "North Elevation",
            "East Elevation",
            "South Elevation",
            "West Elevation"
        ]
    );
    let s = env.document.snapshot();
    // The south elevation sees the south wall, cuts nothing.
    let south = spatial::get(&s, views[2]).unwrap();
    let drawing = plan::build_vertical(&s, &south, &Filter::default(), &Cancel::new()).unwrap();
    assert!(
        drawing
            .links
            .iter()
            .all(|l| l.class != VisibilityClass::Cut)
    );
    assert!(drawing.links.iter().any(|l| l.source == walls[0]));
    // Asked again, the four stay the four.
    let again = env
        .run("archbuilder.view.create_elevations", json!({}))
        .unwrap();
    assert_eq!(again.value["views"], made.value["views"]);
    assert_eq!(
        spatial::objects(&env.document.snapshot(), MODEL_VIEW).len(),
        4
    );
    env.undo();
    assert!(spatial::objects(&env.document.snapshot(), MODEL_VIEW).is_empty());
}

#[test]
fn a_low_hip_roof_shows_its_hips_in_an_elevation() {
    use arc_draft::display::Shape;
    let env = Env::new();
    env.room();
    let roof = env.id(
        "archbuilder.roof.create",
        json!({"picks": [[3.0, 2.0]], "base_offset": 3.0, "slope": "15 deg"}),
        "roof",
    );
    let made = env
        .run("archbuilder.view.create_elevations", json!({}))
        .unwrap();
    let south: ObjectId = made.value["views"][2].as_str().unwrap().parse().unwrap();
    let s = env.document.snapshot();
    let south = spatial::get(&s, south).unwrap();
    let drawing = plan::build_vertical(&s, &south, &Filter::default(), &Cancel::new()).unwrap();
    // A hip of a 15 degree roof is a crease of 21 degrees: under the default 30, it was left out
    // and the roof drew only its eave box and a detached ridge.
    let slanted = drawing
        .links
        .iter()
        .zip(&drawing.list.primitives)
        .filter(|(l, _)| l.source == roof)
        .filter_map(|(_, p)| match &p.shape {
            Shape::Stroke { curve, .. } => curve.bounding_box(),
            _ => None,
        })
        .filter(|b| b.max().x - b.min().x > 0.3 && b.max().y - b.min().y > 0.3)
        .count();
    assert!(slanted >= 2, "{slanted} slanted lines");
}

#[test]
fn a_stair_behind_the_south_wall_is_not_drawn_in_the_south_elevation() {
    let env = Env::new();
    let walls = env.room();
    let stair = env.id(
        "archbuilder.stair.create",
        json!({"start": [1.0, 1.5], "to": [5.0, 1.5]}),
        "stair",
    );
    let made = env
        .run("archbuilder.view.create_elevations", json!({}))
        .unwrap();
    let south: ObjectId = made.value["views"][2].as_str().unwrap().parse().unwrap();
    let s = env.document.snapshot();
    let object = spatial::get(&s, south).unwrap();
    let drawing = plan::build_vertical(&s, &object, &Filter::default(), &Cancel::new()).unwrap();
    // Hidden-line removal culls what stands behind the wall: only slivers of the stair's feet
    // that lie on the wall's own bottom line (the ground) remain, and the end of its railing over
    // the top of the wall.
    let lowest = drawing
        .links
        .iter()
        .zip(&drawing.list.primitives)
        .filter(|(l, _)| l.source == stair)
        .filter_map(|(_, p)| match &p.shape {
            arc_draft::display::Shape::Stroke { curve, .. } => curve.bounding_box(),
            _ => None,
        })
        .filter(|b| b.max().y > 1e-3)
        .map(|b| b.min().y)
        .fold(f64::INFINITY, f64::min);
    assert!(lowest > 3.0 - 1e-3, "{lowest}");
    assert!(drawing.links.iter().any(|l| l.source == walls[0]));
}

/// The head and the sill of a window are drawn along the window only, not across the facade where
/// the solids of the wall part.
#[test]
fn an_opening_draws_no_lines_across_the_facade() {
    let env = Env::new();
    let walls = env.room();
    env.run(
        "archbuilder.window.place",
        json!({"wall": walls[0].to_string(), "distance": 2.0, "width": 1.2, "height": 1.0, "sill": 0.9}),
    )
    .unwrap();
    let made = env
        .run("archbuilder.view.create_elevations", json!({}))
        .unwrap();
    let south: ObjectId = made.value["views"][2].as_str().unwrap().parse().unwrap();
    let s = env.document.snapshot();
    let view = spatial::get(&s, south).unwrap();
    let drawing = plan::build_vertical(&s, &view, &Filter::default(), &Cancel::new()).unwrap();
    let mut at_head = 0;
    for (p, l) in drawing.list.primitives.iter().zip(&drawing.links) {
        let arc_draft::display::Shape::Stroke { curve, .. } = &p.shape else {
            continue;
        };
        let points = plan::flatten(curve);
        let (Some(a), Some(b)) = (points.first(), points.last()) else {
            continue;
        };
        if walls.contains(&l.source)
            && [0.9, 1.9]
                .iter()
                .any(|z| (a[1] - z).abs() < 1e-3 && (b[1] - z).abs() < 1e-3)
        {
            at_head += 1;
            assert!((a[0] - b[0]).abs() < 1.21, "{a:?} {b:?}");
        }
    }
    assert!(at_head >= 2);
}

#[test]
fn a_walk_follows_the_path_at_eye_height_and_takes_more_cameras() {
    use archbuilder_commands::walk::{VIEW_CREATE_WALK, VIEW_SET_WALK};
    let env = Env::new();
    let made = env
        .run(
            VIEW_CREATE_WALK,
            json!({"points": [[0.0, 0.0], [6.0, 0.0], [6.0, 6.0]]}),
        )
        .unwrap()
        .value;
    let id: arc_base::ObjectId = made["view"].as_str().unwrap().parse().unwrap();
    let view = || archbuilder_model::model_view::settings(&env.document.snapshot(), id);
    let first = view().unwrap();
    let walk = first.walk.unwrap();
    assert_eq!(walk.cameras.len(), 3);
    assert_eq!(first.camera.unwrap().eye, [0.0, 0.0, 1.65]);
    assert!((walk.seconds - 10.0).abs() < 1e-9);

    let set = |params: serde_json::Value| env.run(VIEW_SET_WALK, params);
    let name = id.to_string();
    set(json!({"view": name, "eye": [1.0, 1.0, 9.0], "target": [5.0, 5.0, 0.0]})).unwrap();
    set(json!({"view": name, "seconds": 20.0})).unwrap();
    let walk = view().unwrap().walk.unwrap();
    assert_eq!((walk.cameras.len(), walk.seconds), (4, 20.0));
    for _ in 0..3 {
        set(json!({"view": name, "remove_last": true})).unwrap();
    }
    assert!(view().unwrap().walk.is_none(), "one camera is no walk");
    assert!(env.document.undo().wait().unwrap().value);
    assert_eq!(view().unwrap().walk.unwrap().cameras.len(), 2);
    for bad in [
        json!({"view": name, "seconds": 0.0}),
        json!({"view": name, "eye": [0.0, 0.0, 0.0]}),
    ] {
        assert!(set(bad).is_err());
    }
}

/// A 3D view is a line drawing on a sheet: the section box cuts it, and the solids of a wall leave
/// no lines across its face.
#[test]
fn a_3d_view_goes_on_a_sheet_as_lines() {
    let env = Env::new();
    let walls = env.room();
    env.run(
        "archbuilder.window.place",
        json!({"wall": walls[0].to_string(), "distance": 2.0, "width": 1.2, "height": 1.0, "sill": 0.9}),
    )
    .unwrap();
    // From the south and above: x on paper is x of the project less that of the target.
    let view = env.id(
        "archbuilder.view.create_3d",
        json!({"eye": [3.0, -28.0, 21.0], "target": [3.0, 2.0, 1.0], "perspective": false}),
        "view",
    );
    let sheet = env.id(
        "archbuilder.sheet.create",
        json!({"number": "A-1", "name": "3D"}),
        "sheet",
    );
    env.run(
        "archbuilder.sheet.place_view",
        json!({"sheet": sheet.to_string(), "view": view.to_string()}),
    )
    .unwrap();
    let draw = || {
        let s = env.document.snapshot();
        let object = spatial::get(&s, view).unwrap();
        archbuilder_model::drawing::view_drawing(&s, &object, &Cancel::new()).unwrap()
    };
    let whole = draw();
    let (lo, hi) = whole.bounds().unwrap();
    assert!(
        (lo[0] + hi[0]).abs() < 1.0e-6 && hi[0] > 3.0 && hi[0] < 4.0,
        "{lo:?} {hi:?}"
    );
    // The outer face of the south wall at the sill and the head: the lines there end at the window.
    let thickness = hi[0] - 3.0;
    let (up_y, up_z) = (20.0 / 1300.0_f64.sqrt(), 30.0 / 1300.0_f64.sqrt());
    let mut found = 0;
    for p in whole.primitives.iter().filter(|p| p.source == walls[0]) {
        let arc_draft::display::Shape::Stroke { curve, .. } = &p.shape else {
            continue;
        };
        let points = plan::flatten(curve);
        let (Some(a), Some(b)) = (points.first(), points.last()) else {
            continue;
        };
        let at = |z: f64| (a[1] - (up_z * (z - 1.0) - up_y * (thickness + 2.0))).abs() < 1.0e-3;
        if (a[1] - b[1]).abs() < 1.0e-6 && (at(0.9) || at(1.9)) {
            found += 1;
            assert!((a[0] - b[0]).abs() < 1.21, "{a:?} {b:?}");
        }
    }
    assert!(found >= 2);

    env.run(
        "archbuilder.view.set_section_box",
        json!({"view": view.to_string(), "on": true, "min": [-1.0, -1.0, -1.0], "max": [3.0, 5.0, 1.4]}),
    )
    .unwrap();
    let (_, cut) = draw().bounds().unwrap();
    assert!(cut[0].abs() < 1.0e-3 && cut[1] < hi[1], "{cut:?}");

    // In perspective what is nearer than the target is drawn larger.
    env.run(
        "archbuilder.view.set_section_box",
        json!({"view": view.to_string(), "on": false}),
    )
    .unwrap();
    env.run(
        "archbuilder.view.set_camera",
        json!({"view": view.to_string(), "eye": [3.0, -18.0, 1.5], "target": [3.0, 2.0, 1.5], "perspective": true}),
    )
    .unwrap();
    let (lo, hi) = draw().bounds().unwrap();
    let near = (3.0 + thickness) * 20.0 / (18.0 - thickness);
    assert!(
        (hi[0] - near).abs() < 1.0e-3 && (lo[0] + near).abs() < 1.0e-3,
        "{lo:?} {hi:?} {near}"
    );
}

/// A 3D view takes the building apart, on the sheet too: the upper storey, the roof and what is
/// moved by hand are drawn away from their place, a window moves with its wall. The model stays as
/// it is.
#[test]
fn a_3d_view_takes_the_building_apart() {
    use archbuilder_model::explode::{self, Explode};
    let env = Env::new();
    let walls = env.room();
    let window = env.id(
        "archbuilder.window.place",
        json!({"wall": walls[0].to_string(), "distance": 2.0, "width": 1.2, "height": 1.0, "sill": 0.9}),
        "insert",
    );
    let first = spatial::lowest_storey(&env.document.snapshot()).unwrap().id;
    let snapshot = env.document.snapshot();
    let up = spatial::storeys(&snapshot, spatial::buildings(&snapshot)[0].id)
        .into_iter()
        .find(|s| s.storey.id != first)
        .unwrap()
        .storey
        .id;
    let above = env.id(
        "archbuilder.wall.create",
        json!({"storey": up.to_string(), "start": [0.0, 0.0], "end": [6.0, 0.0], "height": 3.0}),
        "wall",
    );
    // From the south, level: y on paper is z of the project less that of the target.
    let view = env.id(
        "archbuilder.view.create_3d",
        json!({"eye": [3.0, -28.0, 0.0], "target": [3.0, 2.0, 0.0], "perspective": false}),
        "view",
    );
    let top = || {
        let s = env.document.snapshot();
        let object = spatial::get(&s, view).unwrap();
        let drawn = archbuilder_model::drawing::view_drawing(&s, &object, &Cancel::new()).unwrap();
        drawn.bounds().unwrap().1
    };
    let before = top();
    env.run(
        "archbuilder.view.set_display",
        json!({"view": view.to_string(), "explode_storeys": 4.0}),
    )
    .unwrap();
    assert!((top()[1] - before[1] - 4.0).abs() < 1.0e-6, "{:?}", top());
    env.run(
        "archbuilder.view.displace",
        json!({"view": view.to_string(), "elements": [walls[0].to_string()], "offset": [10.0, 0.0, 1.0]}),
    )
    .unwrap();
    let offsets = || {
        let s = env.document.snapshot();
        let object = spatial::get(&s, view).unwrap();
        let apart = Explode {
            storeys: 4.0,
            tops: 0.0,
        };
        explode::offsets(&s, Some(&object), apart)
    };
    let by = offsets();
    assert_eq!(by.get(&above), Some(&[0.0, 0.0, 4.0]));
    assert_eq!(by.get(&window), Some(&[10.0, 0.0, 1.0]), "with its wall");
    assert_eq!(by.get(&walls[1]), None);
    assert!((top()[0] - before[0] - 10.0).abs() < 1.0e-6);
    // Drawn by hand the lines waver, and stay where they are.
    env.run(
        "archbuilder.view.set_display",
        json!({"view": view.to_string(), "hand": 100}),
    )
    .unwrap();
    let hand = top()[0] - before[0] - 10.0;
    assert!(hand != 0.0 && hand.abs() < 0.3, "{hand}");
    env.run(
        "archbuilder.view.displace",
        json!({"view": view.to_string()}),
    )
    .unwrap();
    assert_eq!(offsets().get(&window), None);
    for bad in [
        json!({"view": view.to_string(), "offset": [1.0, 0.0, 0.0]}),
        json!({"view": view.to_string(), "elements": [walls[0].to_string()], "offset": [2000.0, 0.0, 0.0]}),
        json!({"view": view.to_string(), "elements": [view.to_string()], "offset": [1.0, 0.0, 0.0]}),
        json!({"view": walls[0].to_string()}),
    ] {
        assert!(env.run("archbuilder.view.displace", bad).is_err());
    }
}

#[test]
fn an_elevation_is_presented_with_shadows_an_outline_and_far_lines_that_fade() {
    use arc_draft::display::Shape;
    const SET: &str = "archbuilder.view.set_presentation";
    let env = Env::new();
    let walls = env.room();
    let made = env
        .run("archbuilder.view.create_elevations", json!({}))
        .unwrap();
    let south: ObjectId = made.value["views"][2].as_str().unwrap().parse().unwrap();
    // A wall behind the room, higher than it, and one before its south side.
    let storey = spatial::get(&env.document.snapshot(), walls[0])
        .unwrap()
        .header
        .owner
        .unwrap();
    for (a, b, height) in [
        ([-3.0, 9.0], [9.0, 9.0], 6.0),
        ([1.0, -1.0], [2.0, -1.0], 1.5),
    ] {
        env.run(
            "archbuilder.wall.create",
            json!({"storey": storey.to_string(), "start": a, "end": b, "height": height}),
        )
        .unwrap();
    }
    let draw = || {
        let s = env.document.snapshot();
        let view = spatial::get(&s, south).unwrap();
        plan::build_vertical(&s, &view, &Filter::default(), &Cancel::new()).unwrap()
    };
    let shadow = |d: &arc_view::ViewResult| {
        assert_eq!(d.list.primitives.len(), d.links.len());
        d.list.primitives.iter().find_map(|p| match &p.shape {
            Shape::Region(region) if p.source == south => Some(
                region
                    .parts()
                    .iter()
                    .map(|p| p.outer().signed_area())
                    .sum::<f64>(),
            ),
            _ => None,
        })
    };
    let heaviest = |d: &arc_view::ViewResult| {
        d.list
            .primitives
            .iter()
            .filter_map(|p| p.lineweight.as_ref()?.value)
            .fold(0.0, f64::max)
    };
    let plain = draw();
    assert_eq!(shadow(&plain), None);
    env.run(SET, json!({"view": south.to_string(), "shadows": true}))
        .unwrap();
    // The low wall, 0.8 m before the room, throws a shadow as far aside and down on it.
    let area = shadow(&draw()).unwrap();
    assert!(area > 0.4 && area < 1.0, "{area}");
    env.run(
        SET,
        json!({"view": south.to_string(), "shadows": false, "outline": 1.0, "fade": 80}),
    )
    .unwrap();
    let drawn = draw();
    assert_eq!(shadow(&drawn), None);
    assert!(heaviest(&drawn) > 2.0 * heaviest(&plain));
    let faint = |d: &arc_view::ViewResult| {
        d.list
            .primitives
            .iter()
            .any(|p| p.color.as_ref().is_some_and(|c| c.value.rgba.a < 0.5))
    };
    assert!(faint(&drawn) && !faint(&plain));
    // A plan has no presentation, and undo takes this one back.
    let s = env.document.snapshot();
    let ground = archbuilder_model::view::of_storey(&s, storey)[0].id;
    assert!(
        env.run(SET, json!({"view": ground.to_string(), "shadows": true}))
            .is_err()
    );
    env.undo();
    env.undo();
    assert_eq!(draw().list.primitives.len(), plain.list.primitives.len());
}

/// A section is cut open in 3D where it runs, and its light and its people are its settings.
#[test]
fn a_section_is_presented_cut_open_in_perspective() {
    let env = Env::new();
    env.room();
    let section = |start: [f64; 2], end: [f64; 2]| {
        env.id(
            "archbuilder.view.create_section",
            json!({"start": start, "end": end, "depth": 9.0}),
            "view",
        )
    };
    let straight = section([-1.0, 1.0], [7.0, 1.0]);
    let made = env.id(
        "archbuilder.view.present",
        json!({"view": straight}),
        "view",
    );
    let s = env.document.snapshot();
    let object = spatial::get(&s, made).unwrap();
    let view = ModelView::from_values(&object.values).unwrap();
    let camera = view.camera.unwrap();
    assert!(camera.perspective && camera.eye[1] < 1.0 && camera.target[1] == 1.0);
    let (lo, hi) = view.corners.unwrap();
    assert!(view.section_box && lo[0] == -1.0 && lo[1] == 1.0);
    assert!(hi[0] == 7.0 && hi[1] == 10.0);
    let (_, look) = archbuilder_model::view_look::of_view(&s, &object).unwrap();
    assert!(look.entourage && look.shadows && look.sunlight);
    let askew = section([-1.0, 1.0], [7.0, 3.0]);
    let refused = env
        .run("archbuilder.view.present", json!({"view": askew}))
        .unwrap_err();
    assert_eq!(refused.code(), "ab.cmd.view_skewed");
}
