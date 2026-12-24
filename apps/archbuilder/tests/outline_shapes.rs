//! The shapes of the floor, ceiling, roof and separation line tools, through the window.

#![allow(clippy::unwrap_used, reason = "test code")]

mod common;

use arc_ui::egui;
use archbuilder_model::spatial;
use archbuilder_model::types::{CEILING, FLOOR, ROOF, SEPARATION};
use common::{Ui, click_at};

fn open(name: &str) -> Ui {
    let ui = Ui::new(name);
    arc_app::shell::platform::install_fonts(ui.ctx());
    ui
}

/// The straight lines painted on the window: a preview adds some.
fn lines(ui: &mut Ui) -> usize {
    ui.frame(Vec::new(), Vec::new());
    ui.painted
        .iter()
        .filter(|c| matches!(c.shape, arc_ui::egui::Shape::LineSegment { .. }))
        .count()
}

fn click_model(ui: &mut Ui, x: f64, y: f64) {
    let at = ui.screen([x, y, 0.0]);
    ui.frame(click_at(at), Vec::new());
    ui.frame(Vec::new(), Vec::new());
}

fn count(ui: &Ui, key: &str) -> usize {
    spatial::objects(&ui.snapshot(), key).len()
}

#[test]
fn a_floor_takes_a_rectangle_and_a_polygon_with_a_preview() {
    let mut ui = open("floor-shapes");
    ui.menu("archbuilder.floor.create");
    ui.line("sketch");
    ui.line("rectangle");
    click_model(&mut ui, -20.0, -10.0);
    let before = lines(&mut ui);
    let at = ui.screen([0.0, 10.0, 0.0]);
    ui.point(at);
    let after = lines(&mut ui);
    assert!(after > before, "{before} {after}");
    click_model(&mut ui, 0.0, 10.0);
    assert_eq!(count(&ui, FLOOR), 1);
    // The sketch mode stays for the next floor.
    ui.line("polygon");
    ui.line("5");
    click_model(&mut ui, 20.0, 0.0);
    click_model(&mut ui, 30.0, 0.0);
    assert_eq!(count(&ui, FLOOR), 2);
}

#[test]
fn a_ceiling_takes_a_circle_and_a_roof_a_rectangle() {
    let mut ui = open("ceiling-shapes");
    ui.menu("archbuilder.ceiling.create");
    ui.line("sketch");
    ui.line("circle");
    click_model(&mut ui, 0.0, 0.0);
    click_model(&mut ui, 10.0, 0.0);
    assert_eq!(count(&ui, CEILING), 1);
    ui.key(arc_ui::egui::Key::Escape);
    ui.menu("archbuilder.roof.create");
    ui.line("sketch");
    ui.line("rectangle");
    // Escape drops the shape, not the tool.
    ui.key(arc_ui::egui::Key::Escape);
    ui.key(arc_ui::egui::Key::Escape);
    ui.line("rectangle");
    click_model(&mut ui, -20.0, -20.0);
    ui.line("@10,8");
    assert_eq!(count(&ui, ROOF), 1);
}

#[test]
fn separation_lines_take_a_rectangle() {
    let mut ui = open("separation-shapes");
    ui.menu("archbuilder.separation.create");
    ui.line("rectangle");
    click_model(&mut ui, -20.0, -20.0);
    let before = lines(&mut ui);
    let at = ui.screen([0.0, 0.0, 0.0]);
    ui.point(at);
    assert!(lines(&mut ui) > before);
    click_model(&mut ui, 0.0, 0.0);
    assert_eq!(count(&ui, SEPARATION), 4);
}

/// Clicks the button `name` of the options strip; true when it was pressed.
fn press(ui: &mut Ui, name: &str) -> bool {
    let node = button(ui, name).unwrap();
    let pressed = node.toggled() == Some(egui::accesskit::Toggled::True);
    let b = node.bounds().unwrap();
    #[allow(clippy::cast_possible_truncation, reason = "screen points")]
    let at = egui::pos2(
        f64::midpoint(b.x0, b.x1) as f32,
        f64::midpoint(b.y0, b.y1) as f32,
    );
    ui.frame(click_at(at), Vec::new());
    ui.frame(Vec::new(), Vec::new());
    pressed
}

fn button(ui: &mut Ui, name: &str) -> Option<egui::accesskit::Node> {
    ui.frame(Vec::new(), Vec::new()).into_iter().find(|n| {
        n.role() == egui::accesskit::Role::Button
            && n.label()
                .is_some_and(|l| l == name || l.starts_with(&format!("{name} (")))
    })
}

#[test]
fn the_strip_offers_the_shapes_and_shows_the_one_in_use() {
    let mut ui = open("floor-buttons");
    // The floor tool starts by picking walls: a shape button switches to the sketch.
    ui.menu("archbuilder.floor.create");
    assert!(!press(&mut ui, "Rectangle"));
    click_model(&mut ui, -20.0, -10.0);
    assert!(press(&mut ui, "Rectangle"), "the shape in use is pressed");
    // Another shape drops the unfinished one.
    press(&mut ui, "Circle");
    click_model(&mut ui, 0.0, 0.0);
    click_model(&mut ui, 5.0, 0.0);
    assert_eq!(count(&ui, FLOOR), 1);
    // The edges are arcs: the area is the circle's.
    let snapshot = ui.snapshot();
    let floor = &spatial::objects(&snapshot, FLOOR)[0];
    let area = archbuilder_model::floor::Derived::of(&snapshot, floor)
        .unwrap()
        .area();
    assert!((area - 25.0 * std::f64::consts::PI).abs() < 2.0, "{area}");
    // Back to lines: three points and Enter.
    press(&mut ui, "Line");
    click_model(&mut ui, 20.0, 0.0);
    click_model(&mut ui, 30.0, 0.0);
    assert!(press(&mut ui, "Line"), "the lines in use are pressed");
    click_model(&mut ui, 30.0, 10.0);
    ui.line("");
    assert_eq!(count(&ui, FLOOR), 2);
    // A roof footprint and a separation line have no arcs.
    ui.key(egui::Key::Escape);
    ui.key(egui::Key::Escape);
    ui.menu("archbuilder.roof.create");
    assert!(button(&mut ui, "Polygon").is_some());
    assert!(button(&mut ui, "Circle").is_none());
    ui.key(egui::Key::Escape);
    ui.key(egui::Key::Escape);
    ui.menu("archbuilder.separation.create");
    assert!(button(&mut ui, "Circle").is_none());
    press(&mut ui, "Rectangle");
    click_model(&mut ui, -20.0, 20.0);
    click_model(&mut ui, -10.0, 30.0);
    assert!(count(&ui, SEPARATION) > 0);
}
