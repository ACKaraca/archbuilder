//! The shapes of the floor, ceiling, roof and separation line tools, through the window.

#![allow(clippy::unwrap_used, reason = "test code")]

mod common;

use arc_ui::egui;
use archbuilder_model::spatial;
use archbuilder_model::types::{self, CEILING, FLOOR, ROOF, SEPARATION};
use common::{Ui, click_at};

/// The running tool and the picked types are kept once for the process (`tool_type`), so the
/// tests of this file run one at a time where they share one (`cargo test`).
static ALONE: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn open(name: &str) -> (Ui, std::sync::MutexGuard<'static, ()>) {
    let alone = ALONE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let ui = Ui::new(name);
    arc_app::shell::platform::install_fonts(ui.ctx());
    (ui, alone)
}

/// The straight lines painted on the window: a preview adds some.
fn lines(ui: &mut Ui) -> usize {
    ui.frame(Vec::new(), Vec::new());
    ui.shapes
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
    let (mut ui, _alone) = open("floor-shapes");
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
    let (mut ui, _alone) = open("ceiling-shapes");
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
    let (mut ui, _alone) = open("separation-shapes");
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

#[test]
fn measuring_reads_a_chain_live_and_creates_nothing() {
    let (mut ui, _alone) = open("measure");
    let before = ui.snapshot().revision();
    ui.menu("archbuilder.measure.points");
    click_model(&mut ui, -20.0, -20.0);
    click_model(&mut ui, -16.0, -20.0);
    let at = ui.screen([-16.0, -17.0, 0.0]);
    ui.point(at);
    ui.frame(Vec::new(), Vec::new());
    let shown = texts(&ui);
    let label = |t: &String| t.starts_with("Length") && t.contains("Enclosed") && t.contains("90°");
    assert!(shown.iter().any(label), "{shown:?}");
    ui.frame(click_at(at), Vec::new());
    ui.key(egui::Key::Enter);
    let at = ui.screen([0.0, 0.0, 0.0]);
    ui.point(at);
    // The result stays in the history, and the tool waits for the next measurement.
    let nodes = ui.frame(Vec::new(), Vec::new());
    let said =
        |n: &egui::accesskit::Node| n.value().or(n.label()).is_some_and(|t| label(&t.into()));
    assert!(nodes.iter().any(said));
    assert_eq!(ui.snapshot().revision(), before);
}

/// The texts painted on the window.
fn texts(ui: &Ui) -> Vec<String> {
    ui.shapes
        .iter()
        .filter_map(|c| match &c.shape {
            egui::Shape::Text(t) => Some(t.galley.text().to_owned()),
            _ => None,
        })
        .collect()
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
    let (mut ui, _alone) = open("floor-buttons");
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
    let (mut ui, _alone) = open("floor-sizes");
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
    let (mut ui, _alone) = open("separation-escape");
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
        ui.shapes.iter().any(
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
    let (mut ui, _alone) = open("floor-type-undo");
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

fn ctrl_z(ui: &mut Ui) {
    let press = |pressed| egui::Event::Key {
        key: egui::Key::Z,
        physical_key: None,
        pressed,
        repeat: false,
        modifiers: egui::Modifiers::COMMAND,
    };
    ui.frame(vec![press(true), press(false)], Vec::new());
    ui.frame(Vec::new(), Vec::new());
}

/// The type names of the elements of `key`, sorted.
fn type_names(ui: &Ui, key: &str, slot: usize) -> Vec<String> {
    let snapshot = ui.snapshot();
    let mut names: Vec<String> = spatial::objects(&snapshot, key)
        .iter()
        .map(|o| {
            let id = o.values[slot]
                .as_ref()
                .and_then(|v| match v {
                    arc_doc::Value::Reference(id) => Some(id),
                    _ => None,
                })
                .unwrap();
            let kind = spatial::get(&snapshot, *id).unwrap();
            types::text(&kind.values, 0).unwrap().to_owned()
        })
        .collect();
    names.sort();
    names
}

#[test]
fn a_picked_type_keeps_the_mode_and_takes_the_element_after_the_one_begun() {
    // Command, elements, the slot of the type, a type picked before the first point, one picked
    // after it, the thickness typed and the type that thickness makes.
    let table = [
        (
            "floor",
            FLOOR,
            types::floor::FLOOR_TYPE,
            "Concrete slab with screed and finish",
            "Generic 200",
            Some(("0.35", "Generic 350")),
        ),
        (
            "ceiling",
            CEILING,
            types::ceiling::CEILING_TYPE,
            "Suspended grid 600 x 600",
            "Generic ceiling 20",
            Some(("0.035", "Ceiling 35")),
        ),
        (
            "roof",
            ROOF,
            types::roof::ROOF_TYPE,
            "Timber rafters with insulation and tiles",
            "Generic roof 300",
            None,
        ),
    ];
    for (name, key, slot, before, after, typed) in table {
        let (mut ui, _alone) = open(&format!("{name}-type-pick"));
        ui.menu(&format!("archbuilder.{name}.create"));
        let pick = |ui: &mut Ui, name: &str| {
            ui.invoke("archbuilder.type.pick", serde_json::json!({"name": name}));
        };
        // Picked before the first point: the sketch mode stays.
        ui.line("sketch");
        pick(&mut ui, before);
        for (x, y) in [(-20.0, 0.0), (-16.0, 0.0), (-16.0, 4.0), (-20.0, 4.0)] {
            click_model(&mut ui, x, y);
        }
        ui.key(egui::Key::Enter);
        assert_eq!(type_names(&ui, key, slot), [before], "{name}");

        // Picked with one point given: the element begun is as it was, the next one has it.
        ui.line("rectangle");
        if let Some((thickness, _)) = typed {
            ui.line("thickness");
            ui.line(thickness);
        }
        click_model(&mut ui, -12.0, 0.0);
        click_model(&mut ui, -8.0, 4.0);
        click_model(&mut ui, -4.0, 0.0);
        pick(&mut ui, after);
        click_model(&mut ui, 0.0, 4.0);
        click_model(&mut ui, 4.0, 0.0);
        click_model(&mut ui, 8.0, 4.0);
        let old = typed.map_or(before, |(_, made)| made);
        let mut expected = [before, old, old, after];
        expected.sort_unstable();
        assert_eq!(type_names(&ui, key, slot), expected, "{name}");

        // Ctrl+Z takes the last element, also after outlines of clicks and a change of shape.
        ctrl_z(&mut ui);
        assert_eq!(count(&ui, key), 3, "{name}");
        ui.line("polygon");
        ctrl_z(&mut ui);
        ctrl_z(&mut ui);
        assert_eq!(count(&ui, key), 2, "{name}");
    }
}

#[test]
fn ctrl_z_after_an_outline_drawn_with_lines_takes_the_floor() {
    let (mut ui, _alone) = open("floor-lines-undo");
    ui.menu("archbuilder.floor.create");
    ui.line("sketch");
    for (x, y) in [(-10.0, 0.0), (-6.0, 0.0), (-6.0, 4.0), (-10.0, 4.0)] {
        click_model(&mut ui, x, y);
    }
    ui.key(egui::Key::Enter);
    assert_eq!(count(&ui, FLOOR), 1);
    ctrl_z(&mut ui);
    assert_eq!(count(&ui, FLOOR), 0);
    assert!(!ui.prompt().is_empty());
}
