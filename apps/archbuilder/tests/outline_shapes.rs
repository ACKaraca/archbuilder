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
    assert!(ui.prompt().contains("6 sides"), "{}", ui.prompt());
    ui.line("sides");
    ui.line("5");
    click_model(&mut ui, 20.0, 0.0);
    click_model(&mut ui, 30.0, 0.0);
    assert_eq!(count(&ui, FLOOR), 2);
    let snapshot = ui.snapshot();
    let mut corners: Vec<usize> = spatial::objects(&snapshot, FLOOR)
        .iter()
        .map(|f| archbuilder_model::floor::Floor::from_values(&f.values))
        .map(|f| f.unwrap().boundary_in(&snapshot).unwrap().loops[0].len())
        .collect();
    corners.sort_unstable();
    assert_eq!(corners, [4, 5]);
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
    // With a shape and no point, one Escape ends the tool, as in the wall tool.
    ui.line("rectangle");
    ui.key(arc_ui::egui::Key::Escape);
    assert!(!ui.prompt().contains("Rectangle"), "{}", ui.prompt());
    ui.menu("archbuilder.roof.create");
    ui.line("sketch");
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

fn point_at(ui: &mut Ui, x: f64, y: f64) {
    let at = ui.screen([x, y, 0.0]);
    ui.point(at);
    ui.frame(Vec::new(), Vec::new());
}

/// Types into the value box at the pointer.
fn type_value(ui: &mut Ui, text: &str) {
    ui.frame(vec![egui::Event::Text(text.into())], Vec::new());
    ui.frame(Vec::new(), Vec::new());
    ui.frame(Vec::new(), Vec::new());
}

fn floor_areas(ui: &Ui) -> Vec<f64> {
    let snapshot = ui.snapshot();
    let mut areas: Vec<f64> = spatial::objects(&snapshot, FLOOR)
        .iter()
        .map(|f| {
            archbuilder_model::floor::Derived::of(&snapshot, f)
                .unwrap()
                .area()
        })
        .collect();
    areas.sort_by(f64::total_cmp);
    areas
}

#[test]
fn shapes_take_typed_sizes_and_stay_with_their_thickness_for_the_next_floor() {
    let mut ui = open("floor-sizes");
    ui.menu("archbuilder.floor.create");
    ui.line("sketch");
    ui.line("circle");
    ui.line("thickness");
    ui.line("0.3");
    click_model(&mut ui, 0.0, 0.0);
    point_at(&mut ui, 4.0, 0.0);
    type_value(&mut ui, "2.5");
    ui.key(egui::Key::Enter);
    let areas = floor_areas(&ui);
    assert_eq!(areas.len(), 1);
    assert!(
        (areas[0] - 6.25 * std::f64::consts::PI).abs() < 0.1,
        "{areas:?}"
    );
    // The circle and the thickness are still in use; the strip still offers the thickness.
    assert!(press(&mut ui, "Circle"));
    assert!(button(&mut ui, "Thickness").is_some());
    // Another shape keeps the thickness: a rectangle typed as a width and a depth.
    press(&mut ui, "Rectangle");
    click_model(&mut ui, 20.0, 0.0);
    point_at(&mut ui, 30.0, 8.0);
    type_value(&mut ui, "4");
    ui.key(egui::Key::Tab);
    type_value(&mut ui, "3");
    ui.key(egui::Key::Enter);
    let areas = floor_areas(&ui);
    assert_eq!(areas.len(), 2);
    assert!((areas[0] - 12.0).abs() < 1e-6, "{areas:?}");
    let snapshot = ui.snapshot();
    for floor in spatial::objects(&snapshot, FLOOR) {
        let derived = archbuilder_model::floor::Derived::of(&snapshot, &floor).unwrap();
        assert!((derived.volume() - derived.area() * 0.3).abs() < 1e-6);
    }
}

#[test]
fn a_shape_with_no_size_is_warned_and_escape_steps_back_in_the_separation_tool() {
    let mut ui = open("separation-escape");
    ui.menu("archbuilder.separation.create");
    ui.line("rectangle");
    assert!(ui.prompt().contains("specify a corner"), "{}", ui.prompt());
    click_model(&mut ui, -20.0, -20.0);
    // Enter with one corner placed keeps the rectangle.
    ui.line("");
    assert!(ui.prompt().contains("opposite corner"), "{}", ui.prompt());
    // The pointer on the corner just placed gives no rectangle.
    let warned = |ui: &mut Ui| {
        ui.frame(Vec::new(), Vec::new());
        ui.painted.iter().any(
            |c| matches!(&c.shape, egui::Shape::Text(t) if t.galley.text().contains("no shape")),
        )
    };
    point_at(&mut ui, -20.0, -20.0);
    assert!(warned(&mut ui));
    point_at(&mut ui, 0.0, 0.0);
    assert!(!warned(&mut ui));
    // The first Escape hides the shape, the second drops the corner; the tool and shape stay.
    let shown = lines(&mut ui);
    ui.key(egui::Key::Escape);
    assert!(lines(&mut ui) < shown);
    assert!(ui.prompt().contains("opposite corner"), "{}", ui.prompt());
    ui.key(egui::Key::Escape);
    assert!(ui.prompt().contains("specify a corner"), "{}", ui.prompt());
    ui.key(egui::Key::Escape);
    assert!(!ui.prompt().contains("Rectangle"), "{}", ui.prompt());
}

#[test]
fn a_picked_type_takes_the_next_floor_and_undo_takes_one_element_a_press() {
    let mut ui = open("floor-type-undo");
    ui.menu("archbuilder.floor.create");
    for line in ["sketch", "polygon", "sides", "5", "thickness", "0.3"] {
        ui.line(line);
    }
    click_model(&mut ui, -20.0, 0.0);
    click_model(&mut ui, -15.0, 0.0);
    ui.invoke(
        "archbuilder.type.pick",
        serde_json::json!({"name": "Concrete slab with screed and finish"}),
    );
    click_model(&mut ui, 10.0, 0.0);
    click_model(&mut ui, 15.0, 0.0);
    let snapshot = ui.snapshot();
    let mut thickness: Vec<f64> = spatial::objects(&snapshot, FLOOR)
        .iter()
        .map(|f| {
            let derived = archbuilder_model::floor::Derived::of(&snapshot, f).unwrap();
            derived.volume() / derived.area()
        })
        .collect();
    thickness.sort_by(f64::total_cmp);
    assert_eq!(thickness.len(), 2);
    // The typed 0.3 for the first floor, the picked type's own thickness for the second.
    assert!((thickness[0] - 0.26).abs() < 1e-6, "{thickness:?}");
    assert!((thickness[1] - 0.3).abs() < 1e-6, "{thickness:?}");
    for left in [1, 0] {
        ui.menu(arc_app::commands::EDIT_UNDO);
        assert_eq!(count(&ui, FLOOR), left);
        assert!(
            ui.prompt().contains("specify the center"),
            "{}",
            ui.prompt()
        );
    }

    ui.key(egui::Key::Escape);
    ui.menu("archbuilder.separation.create");
    ui.line("rectangle");
    click_model(&mut ui, -20.0, -20.0);
    click_model(&mut ui, -10.0, -10.0);
    assert_eq!(count(&ui, SEPARATION), 4);
    ui.menu(arc_app::commands::EDIT_UNDO);
    assert_eq!(count(&ui, SEPARATION), 0);
    assert!(ui.prompt().contains("specify a corner"), "{}", ui.prompt());
}
