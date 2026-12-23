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
}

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

fn hover(ui: &mut Ui, x: f32, y: f32) {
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
    (ui, Plan { origin, scale })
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
    assert!(ui.prompt().contains("arrangement 1 of"), "{}", ui.prompt());
    // Next and previous step through the list; nothing changes yet.
    ui.line("n");
    assert!(ui.prompt().contains("arrangement 2 of"), "{}", ui.prompt());
    ui.line("p");
    assert!(ui.prompt().contains("arrangement 1 of"), "{}", ui.prompt());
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
    assert!(!ui.prompt().contains("arrangement"), "{}", ui.prompt());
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
fn the_tools_show_what_the_next_click_takes_before_the_click() {
    use arc_ui::ProductOverlay;
    use archbuilder::geometry_tools::GeometryTools;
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
    tools.hover(&s, plan.model(420.0, 450.0), 0.05);
    assert_eq!(dashed(&tools), [true]);
    tools.hover(&s, plan.model(420.0, 200.0), 0.05);
    assert!(tools.overlays().is_empty());
    // The wall picked, the pointer over the column: the wall will give way and is dashed, the
    // column runs through and is solid.
    assert!(
        tools
            .click(&s, plan.model(420.0, 450.0), 0.05)
            .run
            .is_none()
    );
    tools.hover(&s, plan.model(550.0, 450.0), 0.05);
    assert_eq!(dashed(&tools), [true, false]);
    let run = tools.click(&s, plan.model(550.0, 450.0), 0.05).run.unwrap();
    assert_eq!(run.command, "archbuilder.body.join");
    assert!(!tools.running() && tools.overlays().is_empty());
    // Paint face: the side under the pointer is marked, one line along that face.
    tools.start("archbuilder.face.paint", &s, &[]);
    let above = plan.model(500.0, 448.0);
    tools.hover(&s, above, 0.05);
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
            .click(&s, plan.model(750.0, 450.0), 0.05)
            .notice
            .is_none()
    );
    assert!(
        tools
            .overlays()
            .iter()
            .any(|o| matches!(o, ProductOverlay::Label { text, .. } if text.starts_with("1/")))
    );
    assert!(tools.text(&s, "next").run.is_none());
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
    use archbuilder::geometry_tools::{GeometryTools, command_of};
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
        tools.hover(&s, along(r), 0.1);
    });
    tools.click(&s, [10.5, 8.0], 0.1);
    timed("join: the pointer over the second body", 200, &mut |r| {
        tools.hover(&s, along(r), 0.1);
    });
    tools.start(command_of("corner").unwrap(), &s, &[]);
    timed(
        "corner: a click on a corner, with its list and ghost",
        200,
        &mut |r| {
            tools.click(&s, [f64::from(5 + r % 10), 11.0], 0.1);
        },
    );
    tools.start(command_of("paintface").unwrap(), &s, &[]);
    timed("paint face: the pointer over a side", 200, &mut |r| {
        tools.hover(&s, [along(r)[0], 8.05], 0.1);
    });
}
