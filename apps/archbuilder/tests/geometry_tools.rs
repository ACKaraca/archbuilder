//! The tools of joins, cuts, corners and face regions through the window without a display:
//! menu entries and typed words start them, the prompt asks, clicks pick the real elements under
//! the pointer in a plan view, Escape steps back once, and each action is one undo step.

#![allow(clippy::unwrap_used, clippy::panic, reason = "test code")]

mod common;

use arc_base::ObjectId;
use arc_ui::{Intent, egui};
use archbuilder::shortcuts::ui;
use archbuilder_model::types::{BODY_CUT, BODY_JOIN, COLUMN, FACE_REGION, WALL};
use archbuilder_model::wall::{JoinStyle, Wall};
use archbuilder_model::{bodies, face_region, spatial};
use common::Ui;
use serde_json::json;

/// Where the pixels of the plan view are in the model: `model = origin + pixel * scale`.
struct Plan {
    origin: [f64; 2],
    scale: [f64; 2],
    /// Held while the test runs: see [`ALONE`].
    _alone: std::sync::MutexGuard<'static, ()>,
}

/// The tests of this file run one at a time. Their documents are made from one seed, so their
/// storeys have the same identifiers, and the model keeps only a few drawings for one
/// identifier: side by side, one test's drawing could be dropped for another's between the
/// moment it is built here and the click that reads it.
static ALONE: std::sync::Mutex<()> = std::sync::Mutex::new(());

impl Plan {
    fn model(&self, x: f32, y: f32) -> [f64; 2] {
        [
            self.origin[0] + f64::from(x) * self.scale[0],
            self.origin[1] + f64::from(y) * self.scale[1],
        ]
    }
}

fn snapshot(ui: &Ui) -> arc_doc::Snapshot {
    let tab = ui.app.active().unwrap();
    ui.app.tab(tab).unwrap().document().snapshot()
}

/// Builds the drawing of the open plan view for the document as it is, as the workers of the
/// application do after every change: the headless window runs none, and the tools take only
/// what that drawing has under the pointer.
fn draw(ui: &Ui) {
    let tab = ui.app.active().unwrap();
    let s = snapshot(ui);
    let view = archbuilder::plan_state::current_in(tab, &s).and_then(|v| spatial::get(&s, v));
    if let Some(view) = view {
        let filter = archbuilder::plan_state::filter(view.id);
        let built = archbuilder_model::plan::build(&s, &view, &filter, &arc_base::Cancel::new());
        assert!(built.is_some());
    }
}

fn hover(ui: &mut Ui, x: f32, y: f32) {
    draw(ui);
    ui.frame(
        vec![egui::Event::PointerMoved(egui::pos2(x, y))],
        Vec::new(),
    );
}

fn click(ui: &mut Ui, x: f32, y: f32) {
    hover(ui, x, y);
    ui.frame(common::click_at(egui::pos2(x, y)), Vec::new());
    ui.frame(Vec::new(), Vec::new());
}

fn undo(ui: &mut Ui) {
    let tab = ui.app.active().unwrap();
    assert!(ui.app.undo(tab).unwrap());
    ui.frame(Vec::new(), Vec::new());
}

/// A window with the plan of the lowest storey open, and where its pixels are in the model: two
/// walls are drawn by clicks, read back and deleted again.
fn plan(name: &str) -> (Ui, Plan) {
    let alone = ALONE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    // Each test has a data folder of its own: they run side by side.
    let mut ui = Ui::new(name);
    let storey = spatial::lowest_storey(&snapshot(&ui)).unwrap().id;
    ui.frame(
        Vec::new(),
        vec![Intent::new(ui::OPEN_VIEW).with("storey", storey.to_string())],
    );
    ui.frame(Vec::new(), Vec::new());
    ui.line("wall");
    for (x, y) in [(300.0, 500.0), (800.0, 500.0), (800.0, 250.0)] {
        click(&mut ui, x, y);
    }
    ui.key(egui::Key::Escape);
    ui.key(egui::Key::Escape);
    let s = snapshot(&ui);
    let walls: Vec<Wall> = spatial::objects(&s, WALL)
        .iter()
        .map(|w| Wall::from_values(&w.values).unwrap())
        .collect();
    assert_eq!(walls.len(), 2);
    // The first wall runs along the screen's x, the second along its y: a plan is not turned.
    // The first wall runs along the screen's x and the second up its y: a plan is not turned.
    // The points the wall tool took may be moved a little (a start onto an axis), so the scale
    // is read from the x of the first wall, which nothing moved, and the origin from the last
    // point; a plan has one scale and the screen's y runs down.
    let (a, b, c) = (walls[0].start, walls[0].end, walls[1].end);
    assert!((a[1] - b[1]).abs() < 1e-6 && (b[0] - c[0]).abs() < 1e-6);
    let step = (b[0] - a[0]) / 500.0;
    let scale = [step, -step];
    let origin = [c[0] - 800.0 * step, c[1] + 250.0 * step];
    undo(&mut ui);
    undo(&mut ui);
    assert_eq!(ui.count(WALL), 0);
    (
        ui,
        Plan {
            origin,
            scale,
            _alone: alone,
        },
    )
}

/// A wall along the screen from pixel 350 to 750 at the height 450, and a column in its middle.
fn wall_and_column(ui: &mut Ui, plan: &Plan) -> (ObjectId, ObjectId) {
    ui.invoke(
        "archbuilder.wall.create",
        json!({"start": plan.model(350.0, 450.0), "end": plan.model(750.0, 450.0),
               "thickness": 0.2, "height": 3.0}),
    );
    ui.invoke(
        "archbuilder.column.create",
        json!({"at": plan.model(550.0, 450.0), "section": "40x40", "height": 3.0}),
    );
    let s = snapshot(ui);
    (
        spatial::objects(&s, WALL)[0].id,
        spatial::objects(&s, COLUMN)[0].id,
    )
}

#[test]
fn join_and_cut_pick_two_bodies_under_the_pointer_and_escape_steps_back() {
    let (mut ui, plan) = plan("geometry-join");
    let (wall, column) = wall_and_column(&mut ui, &plan);
    // The menu entry starts the tool, which asks for the first body.
    ui.menu("archbuilder.body.join");
    assert!(ui.prompt().contains("first body"), "{}", ui.prompt());
    // A click on empty space takes nothing and the tool keeps asking.
    click(&mut ui, 400.0, 200.0);
    assert!(ui.prompt().contains("first body"), "{}", ui.prompt());
    // A click on the wall, away from the column: the prompt names it and asks for the second.
    click(&mut ui, 420.0, 450.0);
    assert!(ui.prompt().contains("goes with"), "{}", ui.prompt());
    // Escape steps back to the first body, a second Escape ends the tool; nothing was made.
    ui.key(egui::Key::Escape);
    assert!(ui.prompt().contains("first body"), "{}", ui.prompt());
    ui.key(egui::Key::Escape);
    assert!(!ui.prompt().contains("body"), "{}", ui.prompt());
    assert_eq!(ui.count(BODY_JOIN), 0);
    // Again, to the end: the wall, then the column where it stands in the wall.
    ui.line("join");
    click(&mut ui, 420.0, 450.0);
    click(&mut ui, 550.0, 450.0);
    let joins = bodies::joins(&snapshot(&ui));
    assert_eq!(joins.len(), 1);
    assert!(joins[0].is_of(wall, column));
    assert!(!ui.prompt().contains("body"), "{}", ui.prompt());
    // One undo step.
    undo(&mut ui);
    assert_eq!(ui.count(BODY_JOIN), 0);
    // Cut: the first click is the body that is cut, the second the cutter.
    ui.menu("archbuilder.body.cut");
    assert!(ui.prompt().contains("body to cut"), "{}", ui.prompt());
    click(&mut ui, 420.0, 450.0);
    assert!(ui.prompt().contains("that cuts"), "{}", ui.prompt());
    click(&mut ui, 550.0, 450.0);
    let cuts = bodies::cuts(&snapshot(&ui));
    assert_eq!(
        (cuts.len(), cuts[0].target, cuts[0].cutter),
        (1, wall, column)
    );
    undo(&mut ui);
    assert_eq!(ui.count(BODY_CUT), 0);
    // With exactly the two bodies selected the command runs at once.
    ui.menu(ui::SELECT_ALL);
    assert_eq!(ui.selected(), 2);
    ui.menu("archbuilder.body.join");
    assert_eq!(ui.count(BODY_JOIN), 1);
    assert!(!ui.prompt().contains("body"), "{}", ui.prompt());
}

#[test]
fn the_corner_tool_picks_a_corner_steps_and_applies_in_one_undo_step() {
    let (mut ui, plan) = plan("geometry-corner");
    // An L of two walls of different thickness, meeting at pixel (700, 450).
    for (from, to, thickness) in [
        ((400.0, 450.0), (700.0, 450.0), 0.2),
        ((700.0, 450.0), (700.0, 250.0), 0.3),
    ] {
        ui.invoke(
            "archbuilder.wall.create",
            json!({"start": plan.model(from.0, from.1), "end": plan.model(to.0, to.1),
                   "thickness": thickness}),
        );
    }
    let styles = |ui: &Ui| -> Vec<(JoinStyle, JoinStyle)> {
        spatial::objects(&snapshot(ui), WALL)
            .iter()
            .map(|w| Wall::from_values(&w.values).unwrap())
            .map(|w| (w.start_join, w.end_join))
            .collect()
    };
    let before = styles(&ui);
    ui.line("corner");
    assert!(
        ui.prompt().contains("where the walls meet"),
        "{}",
        ui.prompt()
    );
    // A click away from a corner picks nothing.
    click(&mut ui, 500.0, 300.0);
    assert!(
        ui.prompt().contains("where the walls meet"),
        "{}",
        ui.prompt()
    );
    click(&mut ui, 700.0, 450.0);
    // The prompt names the arrangement in turn: the two walls are of one build-up, so the
    // corner is joined as without a choice.
    assert!(ui.prompt().contains("Corner 1 of"), "{}", ui.prompt());
    assert!(
        ui.prompt().contains("as without a choice"),
        "{}",
        ui.prompt()
    );
    // Next and previous step through the list; nothing changes yet. Each entry is named, and
    // one of them is a butt, whose prompt names the wall that stops.
    ui.line("n");
    assert!(ui.prompt().contains("Corner 2 of"), "{}", ui.prompt());
    let mut named = vec![ui.prompt()];
    ui.line("n");
    named.push(ui.prompt());
    assert!(
        named
            .iter()
            .any(|p| p.contains("stops at the other wall") && p.contains("\"Wall ")),
        "{named:?}"
    );
    ui.line("p");
    ui.line("p");
    assert!(ui.prompt().contains("Corner 1 of"), "{}", ui.prompt());
    ui.line("n");
    assert_eq!(styles(&ui), before);
    // Escape lets the corner go and asks for one again; then pick, step and apply with Enter.
    ui.key(egui::Key::Escape);
    assert!(
        ui.prompt().contains("where the walls meet"),
        "{}",
        ui.prompt()
    );
    click(&mut ui, 700.0, 450.0);
    ui.line("n");
    ui.line("a");
    assert_ne!(styles(&ui), before);
    assert!(!ui.prompt().contains("Corner "), "{}", ui.prompt());
    undo(&mut ui);
    assert_eq!(styles(&ui), before);
}

#[test]
fn paint_face_takes_the_side_under_the_pointer_a_height_and_a_material() {
    let (mut ui, plan) = plan("geometry-face");
    ui.invoke(
        "archbuilder.wall.create",
        json!({"start": plan.model(350.0, 450.0), "end": plan.model(750.0, 450.0),
               "thickness": 0.2, "height": 3.0}),
    );
    let wall = spatial::objects(&snapshot(&ui), WALL)[0].id;
    ui.menu("archbuilder.face.paint");
    assert!(ui.prompt().contains("side of a wall"), "{}", ui.prompt());
    // The wall runs toward +x: its exterior side is on its left, which is up on the screen.
    click(&mut ui, 500.0, 448.0);
    assert!(
        ui.prompt().contains("Height of the band"),
        "{}",
        ui.prompt()
    );
    // Text that is no height is refused and the tool keeps asking.
    ui.line("tall");
    assert!(
        ui.prompt().contains("Height of the band"),
        "{}",
        ui.prompt()
    );
    ui.line("1.2");
    assert!(ui.prompt().contains("Material"), "{}", ui.prompt());
    // Escape steps back to the height.
    ui.key(egui::Key::Escape);
    assert!(
        ui.prompt().contains("Height of the band"),
        "{}",
        ui.prompt()
    );
    ui.line("1.2");
    ui.line("Tile");
    let s = snapshot(&ui);
    let regions = face_region::of_host(&s, wall);
    assert_eq!(regions.len(), 1);
    assert_eq!(regions[0].face, face_region::Face::Exterior);
    assert_eq!(regions[0].material, "Tile");
    let painted = face_region::painted(&s, &spatial::get(&s, wall).unwrap());
    let length = Wall::from_values(&spatial::get(&s, wall).unwrap().values)
        .unwrap()
        .length();
    assert!((painted[0].area.unwrap() - length * 1.2).abs() < 1e-6);
    // The history names the command the menu names.
    let tab = ui.app.active().unwrap();
    let label = ui.app.tab(tab).unwrap().document().undo_label();
    assert!(
        label
            .as_deref()
            .unwrap()
            .contains("ab-cmd-face-paint-label"),
        "{label:?}"
    );
    undo(&mut ui);
    assert_eq!(ui.count(FACE_REGION), 0);
    // The other side, the whole of it (Enter at the height).
    ui.line("paintface");
    click(&mut ui, 500.0, 452.0);
    ui.key(egui::Key::Enter);
    ui.line("Plaster");
    let s = snapshot(&ui);
    let regions = face_region::of_host(&s, wall);
    assert_eq!(regions[0].face, face_region::Face::Interior);
    assert!(regions[0].outline.is_empty());
}

#[test]
fn the_clear_option_of_paint_face_takes_the_paint_on_top_away() {
    let (mut ui, plan) = plan("geometry-clear-paint");
    ui.invoke(
        "archbuilder.wall.create",
        json!({"start": plan.model(350.0, 450.0), "end": plan.model(750.0, 450.0),
               "thickness": 0.2, "height": 3.0}),
    );
    let wall = spatial::objects(&snapshot(&ui), WALL)[0].id;
    for material in ["Plaster", "Tile"] {
        ui.invoke(
            "archbuilder.face.paint",
            json!({"host": wall.to_string(), "material": material}),
        );
    }
    let materials = |ui: &Ui| -> Vec<String> {
        face_region::of_host(&snapshot(ui), wall)
            .iter()
            .map(|r| r.material.clone())
            .collect()
    };
    let clear = |ui: &mut Ui| {
        ui.menu("archbuilder.face.paint");
        let nodes = ui.frame(Vec::new(), Vec::new());
        let option = nodes
            .iter()
            .find(|n| n.label().is_some_and(|l| l.starts_with("Clear paint")))
            .unwrap_or_else(|| panic!("no option: {}", ui.labels()));
        ui.frame(common::click_at(common::center(option)), Vec::new());
        ui.frame(Vec::new(), Vec::new());
        assert!(ui.prompt().contains("painted side"), "{}", ui.prompt());
    };
    // One click, one region, one undo step: the one made last first.
    clear(&mut ui);
    click(&mut ui, 500.0, 448.0);
    assert_eq!(materials(&ui), ["Plaster", ""]);
    clear(&mut ui);
    click(&mut ui, 500.0, 448.0);
    assert_eq!(materials(&ui), ["", ""]);
    undo(&mut ui);
    assert_eq!(materials(&ui), ["Plaster", ""]);
    // The other side has no paint: the tool says so and goes on; Escape is back to painting.
    clear(&mut ui);
    click(&mut ui, 500.0, 452.0);
    assert!(
        ui.labels().contains("Nothing is painted"),
        "{}",
        ui.labels()
    );
    ui.key(egui::Key::Escape);
    assert!(
        ui.prompt().contains("click a side of a wall"),
        "{}",
        ui.prompt()
    );
}

#[test]
fn the_tools_show_what_the_next_click_takes_before_the_click() {
    use arc_ui::ProductOverlay;
    use archbuilder::geometry_tools::{GeometryTools, Scene};
    let (mut ui, plan) = plan("geometry-preview");
    let (wall, _) = wall_and_column(&mut ui, &plan);
    let s = snapshot(&ui);
    let dashed = |tools: &GeometryTools| -> Vec<bool> {
        tools
            .overlays()
            .iter()
            .filter_map(|o| match o {
                ProductOverlay::Path { dashed, .. } => Some(*dashed),
                _ => None,
            })
            .collect()
    };
    let mut tools = GeometryTools::new();
    assert!(tools.start("archbuilder.body.join", &s, &[]).run.is_none());
    assert!(tools.overlays().is_empty());
    // Over the wall: its outline, dashed as a candidate. Over nothing: no outline.
    tools.hover(&s, plan.model(420.0, 450.0), 0.05, &Scene::whole());
    assert_eq!(dashed(&tools), [true]);
    tools.hover(&s, plan.model(420.0, 200.0), 0.05, &Scene::whole());
    assert!(tools.overlays().is_empty());
    // The wall picked, the pointer over the column: the wall will give way and is dashed, the
    // column runs through and is solid.
    assert!(
        tools
            .click(&s, plan.model(420.0, 450.0), 0.05, &Scene::whole())
            .run
            .is_none()
    );
    tools.hover(&s, plan.model(550.0, 450.0), 0.05, &Scene::whole());
    assert_eq!(dashed(&tools), [true, false]);
    let run = tools
        .click(&s, plan.model(550.0, 450.0), 0.05, &Scene::whole())
        .run
        .unwrap();
    assert_eq!(run.command, "archbuilder.body.join");
    assert!(!tools.running() && tools.overlays().is_empty());
    // Paint face: the side under the pointer is marked, one line along that face.
    tools.start("archbuilder.face.paint", &s, &[]);
    let above = plan.model(500.0, 448.0);
    tools.hover(&s, above, 0.05, &Scene::whole());
    let Some(ProductOverlay::Path { points, .. }) = tools.overlays().first() else {
        panic!("the side is marked");
    };
    let line = Wall::from_values(&spatial::get(&s, wall).unwrap().values).unwrap();
    // The exterior face lies 0.1 m to the left of the baseline of a wall by its center.
    assert!((points[0].y - line.start[1] - 0.1).abs() < 1e-9);
    // The corner tool ghosts the arrangement in turn with its place in the list.
    ui.invoke(
        "archbuilder.wall.create",
        json!({"start": plan.model(750.0, 450.0), "end": plan.model(750.0, 250.0)}),
    );
    let s = snapshot(&ui);
    tools.start("archbuilder.wall.corner", &s, &[]);
    assert!(
        tools
            .click(&s, plan.model(750.0, 450.0), 0.05, &Scene::whole())
            .notice
            .is_none()
    );
    assert!(
        tools
            .overlays()
            .iter()
            .any(|o| matches!(o, ProductOverlay::Label { text, .. } if text.starts_with("1/")))
    );
    assert!(tools.text(&s, "next", &Scene::whole()).run.is_none());
    assert!(
        tools
            .overlays()
            .iter()
            .any(|o| matches!(o, ProductOverlay::Label { text, .. } if text.starts_with("2/")))
    );
}

#[test]
#[ignore = "a measurement"]
#[allow(clippy::print_stdout, reason = "a measurement")]
fn the_cost_of_a_preview_of_the_tools_among_1000_walls() {
    // The tools without the window, on a storey of 1012 walls and 100 columns. Run in release:
    // `cargo test --release -p archbuilder --test geometry_tools -- --ignored --nocapture`.
    use arc_command::{Invocation, Invoker, Permission, Session, Surface};
    use arc_doc::{Document, DocumentConfig, Snapshot};
    use archbuilder::geometry_tools::{GeometryTools, Scene, command_of};
    let document = Document::open(
        Snapshot::empty(std::sync::Arc::new(archbuilder_commands::types().unwrap())),
        std::sync::Arc::new(arc_doc::graph::Evaluators::new()),
        DocumentConfig {
            workers: 0,
            ..DocumentConfig::default()
        },
    )
    .unwrap();
    archbuilder_commands::install(&document);
    let registry = archbuilder_commands::registry().unwrap();
    let session = Session::new(Surface::CommandLine, [Permission::Read, Permission::Edit]);
    let run = |command: &str, params: serde_json::Value| {
        let invocation = Invocation {
            seed: 3,
            ..Invocation::new(command, params)
        };
        Invoker::new(&registry)
            .invoke(&document, &session, invocation)
            .unwrap()
            .value
    };
    run("archbuilder.project.new", json!({}));
    for i in 0..=22 {
        for k in 0..22 {
            let (a, b, c) = (f64::from(k), f64::from(k + 1), f64::from(i));
            for (start, end) in [([a, c], [b, c]), ([c, a], [c, b])] {
                run(
                    "archbuilder.wall.create",
                    json!({"start": start, "end": end, "thickness": 0.2, "height": 3.0}),
                );
            }
        }
    }
    for k in 0..100_u32 {
        let at = [f64::from(k % 20) + 0.5, f64::from(k / 20) * 4.0];
        run(
            "archbuilder.column.create",
            json!({"at": at, "section": "40x40", "height": 3.0}),
        );
    }
    let s = document.snapshot();
    println!(
        "{} walls, {} columns",
        spatial::objects(&s, WALL).len(),
        spatial::objects(&s, COLUMN).len()
    );
    let timed = |name: &str, rounds: u32, f: &mut dyn FnMut(u32)| {
        let started = std::time::Instant::now();
        for round in 0..rounds {
            f(round);
        }
        println!("{name}: {:?}", started.elapsed() / rounds);
    };
    let mut tools = GeometryTools::new();
    let along = |round: u32| [10.3 + f64::from(round % 7) * 0.01, 8.0];
    tools.start(command_of("join").unwrap(), &s, &[]);
    timed("join: the pointer over a body", 200, &mut |r| {
        tools.hover(&s, along(r), 0.1, &Scene::whole());
    });
    tools.click(&s, [10.5, 8.0], 0.1, &Scene::whole());
    timed("join: the pointer over the second body", 200, &mut |r| {
        tools.hover(&s, along(r), 0.1, &Scene::whole());
    });
    tools.start(command_of("corner").unwrap(), &s, &[]);
    timed(
        "corner: a click on a corner, with its list and ghost",
        200,
        &mut |r| {
            tools.click(&s, [f64::from(5 + r % 10), 11.0], 0.1, &Scene::whole());
        },
    );
    tools.start(command_of("paintface").unwrap(), &s, &[]);
    timed("paint face: the pointer over a side", 200, &mut |r| {
        tools.hover(&s, [along(r)[0], 8.05], 0.1, &Scene::whole());
    });
}

// The findings of the review of the tools follow.

#[test]
fn the_tools_take_only_what_the_open_view_shows() {
    use archbuilder::geometry_tools::{GeometryTools, Scene};
    let (mut ui, plan) = plan("geometry-shown");
    let (wall, column) = wall_and_column(&mut ui, &plan);
    ui.invoke(
        "archbuilder.wall.create",
        json!({"start": plan.model(750.0, 450.0), "end": plan.model(750.0, 250.0)}),
    );
    let s = snapshot(&ui);
    let storey = spatial::lowest_storey(&s).unwrap().id;
    let over_wall = plan.model(420.0, 450.0);
    let corner = plan.model(750.0, 450.0);
    // A view that hides the wall: no outline over it, a click takes nothing, the corner of the
    // wall is no corner of this view and its side cannot be painted.
    let hidden = |id| id != wall;
    let without_wall = Scene {
        shown: &hidden,
        ..Scene::whole()
    };
    let mut tools = GeometryTools::new();
    for command in [
        "archbuilder.body.join",
        "archbuilder.wall.corner",
        "archbuilder.face.paint",
    ] {
        tools.start(command, &s, &[]);
        let at = if command == "archbuilder.wall.corner" {
            corner
        } else {
            over_wall
        };
        tools.hover(&s, at, 0.05, &without_wall);
        assert!(tools.overlays().is_empty(), "{command}");
        assert!(
            tools.click(&s, at, 0.05, &without_wall).notice.is_some(),
            "{command}"
        );
        assert!(tools.overlays().is_empty(), "{command}");
    }
    // A plan view whose drawing has nothing under the pointer (the wall is on another storey):
    // the model would find the wall there, the tool does not.
    let nothing_drawn = Scene {
        storey: Some(storey),
        under: Some(&[]),
        ..Scene::whole()
    };
    tools.start("archbuilder.body.join", &s, &[]);
    assert!(
        tools
            .click(&s, over_wall, 0.05, &nothing_drawn)
            .notice
            .is_some()
    );
    // The corner tool of a plan view works on the storey of the view alone.
    let other_storey = Scene {
        storey: Some(column),
        ..Scene::whole()
    };
    tools.start("archbuilder.wall.corner", &s, &[]);
    assert!(
        tools
            .click(&s, corner, 0.05, &other_storey)
            .notice
            .is_some()
    );
    let this_storey = Scene {
        storey: Some(storey),
        ..Scene::whole()
    };
    assert!(tools.click(&s, corner, 0.05, &this_storey).notice.is_none());
}

#[test]
fn a_refusal_is_shown_before_the_click_and_a_click_on_it_changes_nothing() {
    use arc_ui::ProductOverlay;
    use archbuilder::geometry_tools::{GeometryTools, Scene};
    let (mut ui, plan) = plan("geometry-refused");
    wall_and_column(&mut ui, &plan);
    // A second column, away from the wall.
    ui.invoke(
        "archbuilder.column.create",
        json!({"at": plan.model(550.0, 250.0), "section": "40x40", "height": 3.0}),
    );
    let s = snapshot(&ui);
    let (on_wall, on_column, on_far) = (
        plan.model(420.0, 450.0),
        plan.model(550.0, 450.0),
        plan.model(550.0, 250.0),
    );
    let warned = |tools: &GeometryTools| {
        tools
            .overlays()
            .iter()
            .filter(|o| {
                matches!(o, ProductOverlay::Styled { color, .. }
                if *color == arc_ui::OverlayColor::Warning)
            })
            .count()
    };
    let scene = Scene::whole();
    let mut tools = GeometryTools::new();
    // Join and cut of bodies that do not touch; swap and remove cut of a pair that is not
    // joined or cut; a cut of a column by a wall is possible, the other way too.
    for (command, second, code) in [
        ("archbuilder.body.join", on_far, Some("ab.cmd.bodies_apart")),
        ("archbuilder.body.cut", on_far, Some("ab.cmd.bodies_apart")),
        (
            "archbuilder.body.swap_priority",
            on_column,
            Some("ab.cmd.not_joined"),
        ),
        (
            "archbuilder.body.remove_cut",
            on_column,
            Some("ab.cmd.not_joined"),
        ),
        ("archbuilder.body.join", on_column, None),
        ("archbuilder.body.cut", on_column, None),
    ] {
        tools.start(command, &s, &[]);
        tools.click(&s, on_wall, 0.05, &scene);
        tools.hover(&s, second, 0.05, &scene);
        assert_eq!(tools.refused().map(|(e, _)| e.code()), code, "{command}");
        assert_eq!(warned(&tools) > 0, code.is_some(), "{command}");
        let reply = tools.click(&s, second, 0.05, &scene);
        match code {
            // Nothing runs, the reason is said, and the tool still asks for the second body.
            Some(code) => {
                assert!(reply.run.is_none(), "{command}");
                assert_eq!(reply.refused.unwrap().code(), code);
                assert!(tools.running());
            }
            None => assert!(reply.run.is_some() && !tools.running(), "{command}"),
        }
    }
    assert_eq!(ui.count(BODY_JOIN) + ui.count(BODY_CUT), 0);
}

#[test]
fn with_equal_walls_the_one_that_gives_way_is_dashed() {
    use arc_ui::ProductOverlay;
    use archbuilder::geometry_tools::{GeometryTools, Scene};
    let (mut ui, plan) = plan("geometry-equal");
    // Two walls of the same thickness that lie half in each other, side by side.
    let step = plan.scale[0];
    let (a, b) = (plan.model(350.0, 450.0), plan.model(750.0, 450.0));
    for shift in [0.0, 0.1] {
        ui.invoke(
            "archbuilder.wall.create",
            json!({"start": [a[0], a[1] + shift], "end": [b[0], b[1] + shift],
                   "thickness": 0.2, "height": 3.0}),
        );
    }
    let s = snapshot(&ui);
    let scene = Scene::whole();
    let mut tools = GeometryTools::new();
    tools.start("archbuilder.body.join", &s, &[]);
    // The lower wall first (a point only it covers), then the upper one.
    let (low, high) = (
        [a[0] + 100.0 * step, a[1] - 0.08],
        [a[0] + 100.0 * step, a[1] + 0.18],
    );
    tools.click(&s, low, 0.01, &scene);
    tools.hover(&s, high, 0.01, &scene);
    assert!(tools.refused().is_none());
    let dashed: Vec<bool> = tools
        .overlays()
        .iter()
        .filter_map(|o| match o {
            ProductOverlay::Path { dashed, .. } => Some(*dashed),
            _ => None,
        })
        .collect();
    // The body named first runs through where nothing else decides: the second is dashed.
    assert_eq!(dashed, [false, true]);
}

#[test]
fn the_words_of_the_tools_are_read_as_names_are_and_a_height_takes_a_comma_with_a_unit() {
    use archbuilder::geometry_tools::{GeometryTools, Scene, command_of, is_word};
    for (word, command) in [
        ("JOİN", "archbuilder.body.join"),
        ("joın", "archbuilder.body.join"),
        ("Join", "archbuilder.body.join"),
        ("GÖVDEBİRLEŞTİR", "archbuilder.body.join"),
        ("GÖVDEAYIR", "archbuilder.body.separate"),
        ("ÖNCELİKTAKAS", "archbuilder.body.swap_priority"),
        ("KESMEKALDIR", "archbuilder.body.remove_cut"),
        ("KÖŞE", "archbuilder.wall.corner"),
        ("YÜZEYBOYA", "archbuilder.face.paint"),
    ] {
        assert_eq!(command_of(word), Some(command), "{word}");
        assert!(is_word(word), "{word}");
    }
    assert!(!is_word("archbuilder.body.join") && !is_word("wall"));
    let (mut ui, plan) = plan("geometry-words");
    for end in [[750.0, 250.0], [950.0, 450.0]] {
        ui.invoke(
            "archbuilder.wall.create",
            json!({"start": plan.model(750.0, 450.0), "end": plan.model(end[0], end[1])}),
        );
    }
    let s = snapshot(&ui);
    let scene = Scene::whole();
    let mut tools = GeometryTools::new();
    // The options of the corner tool in both languages of the catalogs, in any case.
    tools.start("archbuilder.wall.corner", &s, &[]);
    tools.click(&s, plan.model(750.0, 450.0), 0.05, &scene);
    for word in ["SONRAKİ", "önceki", "Next", "PREVIOUS", "ÖNCEKİ", "sonraki"] {
        assert!(tools.text(&s, word, &scene).notice.is_none(), "{word}");
    }
    assert!(tools.text(&s, "sideways", &scene).notice.is_some());
    assert!(tools.text(&s, "UYGULA", &scene).notice.is_none());
    assert!(!tools.running());
    // The height of a band: a comma or a point, with or without a unit.
    for height in ["1,2 m", "1.2 m", "1,2", "1.2", "120 cm"] {
        tools.start("archbuilder.face.paint", &s, &[]);
        tools.click(&s, plan.model(750.0, 350.0), 0.05, &scene);
        assert!(tools.text(&s, height, &scene).notice.is_none(), "{height}");
        let run = tools.text(&s, "Tile", &scene).run.unwrap();
        let top = run.params["outline"][2][1].as_f64().unwrap();
        assert!((top - 1.2).abs() < 1e-9, "{height}: {top}");
    }
}

#[test]
fn what_was_picked_is_looked_at_again_when_the_document_or_the_view_changes() {
    use archbuilder::geometry_tools::{GeometryTools, Scene};
    let (mut ui, plan) = plan("geometry-stale");
    let (wall, _) = wall_and_column(&mut ui, &plan);
    ui.invoke(
        "archbuilder.wall.create",
        json!({"start": plan.model(750.0, 450.0), "end": plan.model(750.0, 250.0)}),
    );
    let s = snapshot(&ui);
    let storey = spatial::lowest_storey(&s).unwrap().id;
    let corner = plan.model(750.0, 450.0);
    let scene = Scene::whole();
    let mut tools = GeometryTools::new();
    // A corner is picked and another arrangement is in turn; then the document changes under
    // the tool (here: that very arrangement is applied by a command, as an undo or a redo
    // would change it). The tool shows the arrangement the corner has now, and applying it
    // changes nothing.
    tools.start("archbuilder.wall.corner", &s, &[]);
    tools.click(&s, corner, 0.05, &scene);
    tools.text(&s, "next", &scene);
    ui.invoke(
        "archbuilder.wall.corner",
        json!({"at": corner, "storey": storey, "arrangement": 2}),
    );
    let changed = snapshot(&ui);
    let reply = tools.text(&changed, "apply", &scene);
    assert!(reply.run.is_none(), "{:?}", reply.run);
    // A corner picked in one view is not held in another.
    tools.start("archbuilder.wall.corner", &changed, &[]);
    tools.click(&changed, corner, 0.05, &scene);
    assert!(tools.prompt().unwrap().message.id.contains("step"));
    let other_view = Scene {
        view: Some(storey),
        ..Scene::whole()
    };
    tools.hover(&changed, corner, 0.05, &other_view);
    assert!(tools.prompt().unwrap().message.id.contains("pick"));
    assert!(tools.overlays().is_empty());
    // A first body that is deleted is asked for again.
    tools.start("archbuilder.body.join", &changed, &[]);
    tools.click(&changed, plan.model(420.0, 450.0), 0.05, &scene);
    assert!(tools.prompt().unwrap().message.id.contains("second"));
    ui.menu(ui::SELECT_ALL);
    ui.invoke("archbuilder.object.delete", json!({}));
    let gone = snapshot(&ui);
    assert!(spatial::get(&gone, wall).is_none());
    tools.hover(&gone, plan.model(550.0, 450.0), 0.05, &scene);
    assert!(tools.prompt().unwrap().message.id.contains("first"));
    assert!(tools.overlays().is_empty());
}

#[test]
fn after_an_undo_the_prompt_names_no_body_that_is_gone_while_the_pointer_rests() {
    let (mut ui, plan) = plan("geometry-undo-prompt");
    wall_and_column(&mut ui, &plan);
    ui.menu("archbuilder.body.join");
    // The column is picked first: the prompt names it and asks for the second body.
    click(&mut ui, 550.0, 450.0);
    assert!(ui.prompt().contains("goes with"), "{}", ui.prompt());
    // The column is undone away, and the pointer does not move: the tool asks for the first
    // body again.
    undo(&mut ui);
    assert_eq!(ui.count(COLUMN), 0);
    assert!(ui.prompt().contains("first body"), "{}", ui.prompt());
}

#[test]
fn a_right_click_steps_back_without_a_menu_and_a_note_keeps_the_words_of_the_tools() {
    let (mut ui, plan) = plan("geometry-right-click");
    let (_, _) = wall_and_column(&mut ui, &plan);
    // What a frame has of menus and their entries: the entries of an open context menu add
    // to it.
    let entries = |nodes: &[egui::accesskit::Node]| {
        nodes
            .iter()
            .filter(|n| {
                matches!(
                    n.role(),
                    egui::accesskit::Role::MenuItem | egui::accesskit::Role::Menu
                )
            })
            .count()
    };
    let idle = entries(&ui.frame(Vec::new(), Vec::new()));
    ui.menu("archbuilder.body.join");
    click(&mut ui, 420.0, 450.0);
    assert!(ui.prompt().contains("goes with"), "{}", ui.prompt());
    // A right click: one step back, as Escape, and the tool goes on.
    let right = |ui: &mut Ui, x: f32, y: f32| {
        let at = egui::pos2(x, y);
        let button = |pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Secondary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        ui.frame(vec![egui::Event::PointerMoved(at)], Vec::new());
        ui.frame(vec![button(true)], Vec::new());
        ui.frame(vec![button(false)], Vec::new());
        ui.frame(Vec::new(), Vec::new())
    };
    let nodes = right(&mut ui, 420.0, 450.0);
    assert!(ui.prompt().contains("first body"), "{}", ui.prompt());
    // No menu opened: none of its entries is on the screen.
    assert_eq!(entries(&nodes), idle);
    // The second right click ends the tool, and still opens no menu.
    let nodes = right(&mut ui, 420.0, 450.0);
    assert!(!ui.prompt().contains("body"), "{}", ui.prompt());
    assert_eq!(entries(&nodes), idle);
    // Without a tool a right click opens the menu, as before (after the moment in which the
    // step back keeps it closed).
    std::thread::sleep(std::time::Duration::from_millis(700));
    let nodes = right(&mut ui, 420.0, 450.0);
    assert!(entries(&nodes) > idle, "{} {idle}", entries(&nodes));
    ui.key(egui::Key::Escape);
    // A text note whose text is a word of these tools stays a note.
    ui.line("archbuilder.annotation.text");
    click(&mut ui, 500.0, 300.0);
    ui.line("corner");
    assert_eq!(
        ui.count(archbuilder_model::types::ANNOTATION),
        1,
        "{}",
        ui.prompt()
    );
    assert!(!ui.prompt().contains("corner"), "{}", ui.prompt());
}

#[test]
fn the_hatch_of_an_overlap_shows_where_the_drawn_plan_has_both_bodies() {
    use archbuilder::geometry_tools::GeometryTools;
    use archbuilder_model::plan::{self, Filter};
    let (mut ui, plan_at) = plan("geometry-hatch");
    let (wall, column) = wall_and_column(&mut ui, &plan_at);
    let tab = ui.app.active().unwrap();
    let s = snapshot(&ui);
    let view = archbuilder::plan_state::current_in(tab, &s)
        .and_then(|v| spatial::get(&s, v))
        .unwrap();
    let cancel = arc_base::Cancel::new();
    let mut tools = GeometryTools::new();
    let hatch = |tools: &mut GeometryTools, filter: &Filter| {
        let built = plan::build(&s, &view, filter, &cancel);
        let drawn = tools.drawn(built.as_ref());
        tools.see(&s, &|id| drawn.contains(&id));
        tools.hatch().len()
    };
    // The plan draws the wall and the column: the pair is hatched.
    let all = hatch(&mut tools, &Filter::default());
    assert!(all > 5, "{all}");
    // The column hidden in the view: the plan does not draw it, and the hatch is gone; so
    // with the wall hidden.
    for hidden in [column, wall] {
        let filter = Filter {
            hidden: [hidden].into(),
            ..Filter::default()
        };
        assert_eq!(hatch(&mut tools, &filter), 0);
    }
    assert_eq!(hatch(&mut tools, &Filter::default()), all);
    // A drawing that is not built yet draws nothing.
    let none = tools.drawn(None);
    assert!(none.is_empty());
}

/// The level plane under the pointer lies behind what a 3D view shows: the face is taken by the
/// view ray, on the wall it meets first and on the side it meets.
#[test]
fn in_3d_paint_face_takes_the_face_the_view_ray_meets() {
    let mut ui = Ui::new("geometry-face-3d");
    for y in [0.0, 3.0] {
        ui.invoke(
            "archbuilder.wall.create",
            json!({"start": [0.0, y], "end": [4.0, y], "thickness": 0.2, "height": 3.0}),
        );
    }
    let front = spatial::objects(&snapshot(&ui), WALL)
        .iter()
        .find(|w| Wall::from_values(&w.values).unwrap().start[1] == 0.0)
        .unwrap()
        .id;
    // Through the middle of the front face, the ray reaches the level plane under the back wall.
    let view = ui.run(
        "archbuilder.view.create_3d",
        json!({"eye": [2.0, -10.0, 6.29], "target": [2.0, 0.0, 1.5]}),
    );
    ui.invoke(ui::OPEN_VIEW, json!({"view": view["view"]}));
    ui.frame(Vec::new(), Vec::new());
    ui.menu("archbuilder.face.paint");
    let face = ui.screen([2.0, -0.1, 1.5]);
    click(&mut ui, face.x, face.y);
    ui.line("");
    ui.line("Tile");
    let s = snapshot(&ui);
    let regions = face_region::of_host(&s, front);
    assert_eq!(regions.len(), 1, "{}", ui.labels());
    // The wall runs toward +x: the side seen from the south is its interior one.
    assert_eq!(regions[0].face, face_region::Face::Interior);
}

#[test]
fn paint_face_tells_the_side_of_a_wall_drawn_on_its_face_from_the_middle() {
    let (mut ui, plan) = plan("geometry-face-line");
    ui.invoke(
        "archbuilder.wall.create",
        json!({"start": plan.model(350.0, 450.0), "end": plan.model(750.0, 450.0),
               "thickness": 0.2, "height": 3.0, "location_line": "exterior"}),
    );
    let wall = spatial::objects(&snapshot(&ui), WALL)[0].id;
    ui.menu("archbuilder.face.paint");
    // The line is the exterior face; just inside the body, that face is still the nearer one.
    click(&mut ui, 500.0, 452.0);
    ui.line("");
    ui.line("Tile");
    let s = snapshot(&ui);
    assert_eq!(
        face_region::of_host(&s, wall)[0].face,
        face_region::Face::Exterior
    );
}

#[test]
fn separate_asks_for_the_second_body_without_saying_it_is_joined() {
    let (mut ui, plan) = plan("geometry-separate-words");
    wall_and_column(&mut ui, &plan);
    ui.language = "tr-TR";
    ui.localizer = archbuilder::localizer(&["tr-TR".to_owned()]).unwrap();
    ui.menu("archbuilder.body.separate");
    click(&mut ui, 400.0, 450.0);
    assert!(
        ui.prompt().contains("İkinci gövdeyi seçin"),
        "{}",
        ui.prompt()
    );
}
