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
use common::{Ui, click_at};
use serde_json::json;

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
    let mut ui = Ui::new("a23");
    ui.menu("archbuilder.wall.create");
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
    let mut ui = Ui::new("shapes");
    ui.menu("archbuilder.wall.create");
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
