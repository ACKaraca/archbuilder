//! The shapes of the wall tool in the headless window: the buttons of the options strip, clicked
//! points and typed values (scenario A23).

#![allow(
    clippy::unwrap_used,
    clippy::panic,
    clippy::cast_possible_truncation,
    reason = "tests"
)]

mod common;

use arc_ui::egui;
use archbuilder_model::room;
use archbuilder_model::spatial;
use archbuilder_model::wall::Wall;
use common::{Ui, click_at};
use serde_json::json;

/// The window with the product's fonts, so the strip is as wide as it is on screen, and the wall
/// tool running.
fn wall_tool(name: &str) -> Ui {
    let mut ui = Ui::new(name);
    arc_app::shell::platform::install_fonts(ui.ctx());
    ui.menu("archbuilder.wall.create");
    ui
}

fn nodes(ui: &mut Ui) -> Vec<egui::accesskit::Node> {
    ui.frame(Vec::new(), Vec::new())
}

/// Clicks the button of the options strip whose label starts with `label`.
fn press(ui: &mut Ui, label: &str) {
    let found = nodes(ui)
        .iter()
        .find(|n| {
            n.role() == egui::accesskit::Role::Button
                && n.label()
                    .is_some_and(|l| l == label || l.starts_with(&format!("{label} (")))
        })
        .and_then(egui::accesskit::Node::bounds);
    let b = found.unwrap_or_else(|| panic!("no button {label}"));
    let at = egui::pos2(
        f64::midpoint(b.x0, b.x1) as f32,
        f64::midpoint(b.y0, b.y1) as f32,
    );
    ui.frame(click_at(at), Vec::new());
    ui.frame(Vec::new(), Vec::new());
}

fn click_model(ui: &mut Ui, x: f64, y: f64) {
    let at = ui.screen([x, y, 0.0]);
    ui.point(at);
    ui.frame(click_at(at), Vec::new());
    ui.frame(Vec::new(), Vec::new());
}

fn type_value(ui: &mut Ui, text: &str) {
    ui.frame(vec![egui::Event::Text(text.into())], Vec::new());
    ui.frame(Vec::new(), Vec::new());
    ui.frame(Vec::new(), Vec::new());
}

fn area(ui: &mut Ui, at: [f64; 2]) -> f64 {
    ui.run("archbuilder.room.place", json!({"points": [at]}));
    let tab = ui.app.active().unwrap();
    let snapshot = ui.app.tab(tab).unwrap().document().snapshot();
    let storey = spatial::lowest_storey(&snapshot).unwrap();
    room::of_storey(&snapshot, storey.id)[0].area().unwrap()
}

#[test]
fn a23_a_rectangle_typed_on_the_inner_face_has_that_clear_size() {
    let mut ui = wall_tool("a23");
    press(&mut ui, "Rectangle");
    press(&mut ui, "Location line");
    press(&mut ui, "Interior face");
    click_model(&mut ui, 0.0, 0.0);
    // The pointer on the other side of the corner: the rectangle grows toward it.
    let toward = ui.screen([-30.0, -20.0, 0.0]);
    ui.point(toward);
    type_value(&mut ui, "3.45");
    ui.key(egui::Key::Tab);
    type_value(&mut ui, "4.20");
    ui.key(egui::Key::Enter);
    assert_eq!(ui.walls(), 4);
    let got = area(&mut ui, [-1.7, -2.1]);
    assert!((got - 14.49).abs() < 1.0e-6, "{got}");
}

#[test]
fn a_rectangle_and_a_circle_by_clicks_are_one_undo_step_each() {
    let mut ui = wall_tool("shapes");
    press(&mut ui, "Rectangle");
    click_model(&mut ui, 0.0, 0.0);
    click_model(&mut ui, 4.0, 3.0);
    assert_eq!(ui.walls(), 4);
    // The tool stays, with the same shape.
    press(&mut ui, "Circle");
    click_model(&mut ui, -4.0, 0.0);
    type_value(&mut ui, "1.5");
    ui.key(egui::Key::Enter);
    assert_eq!(ui.walls(), 6);
    ui.key(egui::Key::Escape);
    ui.menu("app.edit.undo");
    assert_eq!(ui.walls(), 4);
    ui.menu("app.edit.undo");
    assert_eq!(ui.walls(), 0);
}

#[test]
fn a_family_button_goes_through_its_ways_of_drawing() {
    let mut ui = wall_tool("families");
    // Single lines: two clicks a wall, and the next one starts afresh.
    press(&mut ui, "Drawing: Chained lines");
    click_model(&mut ui, -4.0, 3.0);
    click_model(&mut ui, -2.0, 3.0);
    click_model(&mut ui, 2.0, 3.0);
    click_model(&mut ui, 4.0, 3.0);
    assert_eq!(ui.walls(), 2);
    // A path: every click a corner, Enter draws it as one step.
    press(&mut ui, "Drawing: Single lines");
    click_model(&mut ui, -40.0, -20.0);
    click_model(&mut ui, 0.0, -20.0);
    click_model(&mut ui, 0.0, -50.0);
    assert_eq!(ui.walls(), 2);
    ui.key(egui::Key::Enter);
    assert_eq!(ui.walls(), 4);
    // The tool is still there, on the path.
    press(&mut ui, "Drawing: Path");
    ui.key(egui::Key::Escape);
    ui.menu("app.edit.undo");
    assert_eq!(ui.walls(), 2);
}

#[test]
fn a_tangent_arc_leaves_the_last_wall_and_an_arc_by_ends_takes_a_radius() {
    let mut ui = wall_tool("arcs");
    click_model(&mut ui, -40.0, 0.0);
    click_model(&mut ui, 0.0, 0.0);
    press(&mut ui, "Arc shapes");
    press(&mut ui, "Drawing: Center arc");
    press(&mut ui, "Drawing: Arc by ends");
    // One click: the arc leaves the wall just drawn.
    click_model(&mut ui, 20.0, 20.0);
    assert_eq!(ui.walls(), 2);
    press(&mut ui, "Drawing: Tangent arc");
    press(&mut ui, "Drawing: Rounded corner");
    press(&mut ui, "Drawing: Center arc");
    click_model(&mut ui, -40.0, -30.0);
    click_model(&mut ui, 0.0, -30.0);
    let below = ui.screen([-20.0, -60.0, 0.0]);
    ui.point(below);
    type_value(&mut ui, "25");
    ui.key(egui::Key::Enter);
    assert_eq!(ui.walls(), 3);
    let tab = ui.app.active().unwrap();
    let snapshot = ui.app.tab(tab).unwrap().document().snapshot();
    let storey = spatial::lowest_storey(&snapshot).unwrap();
    let mut bulges: Vec<f64> = spatial::walls(&snapshot, storey.id)
        .iter()
        .map(|w| {
            archbuilder_model::wall::Wall::of(&snapshot, w)
                .unwrap()
                .bulge
                .abs()
        })
        .filter(|b| *b != 0.0)
        .collect();
    bulges.sort_by(f64::total_cmp);
    // The tangent arc is a quarter turn; the arc of radius 25 over a chord of 40 is shallower.
    assert!(
        (bulges[0] - (std::f64::consts::PI / 8.0).tan()).abs() < 1.0e-9,
        "{bulges:?}"
    );
    assert!((bulges[1] - 0.5).abs() < 0.02, "{bulges:?}");
}

/// The walls of the lowest storey.
fn walls(ui: &Ui) -> Vec<Wall> {
    let snapshot = ui.snapshot();
    let storey = spatial::lowest_storey(&snapshot).unwrap();
    spatial::walls(&snapshot, storey.id)
        .iter()
        .filter_map(|w| Wall::from_values(&w.values))
        .collect()
}

#[test]
fn a_picked_face_puts_a_wall_against_it_and_an_empty_pick_only_says_so() {
    let mut ui = wall_tool("picks");
    ui.run(
        "archbuilder.floor.create",
        json!({"points": [[-20.0, -10.0], [20.0, -10.0], [20.0, 10.0], [-20.0, 10.0]]}),
    );
    press(&mut ui, "Pick");
    press(&mut ui, "Drawing: Along a line");
    // Far from everything.
    click_model(&mut ui, 0.0, 0.0);
    assert!(walls(&ui).is_empty());
    // Beside the lower edge, inside the floor.
    click_model(&mut ui, 0.0, -9.0);
    let made = walls(&ui);
    assert_eq!(made.len(), 1);
    assert!((made[0].start[1] + 10.0).abs() < 1.0e-9 && (made[0].end[1] + 10.0).abs() < 1.0e-9);
    assert!(
        made[0]
            .plain_footprint()
            .iter()
            .all(|c| c[1] >= -10.0 - 1.0e-9)
    );
}

#[test]
fn a_fillet_is_two_clicks_on_the_walls_with_the_corner_previewed() {
    let mut ui = wall_tool("fillet");
    ui.run(
        "archbuilder.wall.draw",
        json!({"shape": "path", "points": [[20.0, 0.0], [0.0, 0.0], [0.0, 20.0]]}),
    );
    press(&mut ui, "Arc shapes");
    for now in [
        "Drawing: Center arc",
        "Drawing: Arc by ends",
        "Drawing: Tangent arc",
    ] {
        press(&mut ui, now);
    }
    click_model(&mut ui, 10.0, 0.0);
    assert_eq!(walls(&ui).len(), 2);
    click_model(&mut ui, 0.0, 10.0);
    let made = walls(&ui);
    assert_eq!(made.len(), 3);
    let arc = made.iter().find_map(Wall::arc).unwrap();
    assert!((arc.radius - 1.0).abs() < 1.0e-9, "{arc:?}");
}
