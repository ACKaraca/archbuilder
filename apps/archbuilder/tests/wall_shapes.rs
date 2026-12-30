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
use archbuilder_model::types;
use archbuilder_model::wall::{LocationLine, Wall};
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

/// Every text the window shows: labels of its tree and texts painted on the drawing.
fn texts(ui: &mut Ui) -> Vec<String> {
    fn painted(shape: &egui::Shape, out: &mut Vec<String>) {
        match shape {
            egui::Shape::Text(t) => out.push(t.galley.text().to_owned()),
            egui::Shape::Vec(shapes) => shapes.iter().for_each(|s| painted(s, out)),
            _ => {}
        }
    }
    let mut out: Vec<String> = nodes(ui)
        .iter()
        .filter_map(|n| n.label().or_else(|| n.value()).map(str::to_owned))
        .collect();
    for clipped in &ui.shapes {
        painted(&clipped.shape, &mut out);
    }
    out.iter()
        .map(|t| t.replace(['\u{2068}', '\u{2069}'], ""))
        .collect()
}

fn says(ui: &mut Ui, part: &str) -> bool {
    texts(ui).iter().any(|t| t.contains(part))
}

/// Whether the strip names `way` as the one in use: a text of its own that is no button.
fn way_is(ui: &mut Ui, way: &str) -> bool {
    nodes(ui)
        .iter()
        .filter(|n| n.role() != egui::accesskit::Role::Button)
        .filter_map(|n| n.label().or_else(|| n.value()))
        .any(|t| t.replace(['\u{2068}', '\u{2069}'], "") == way)
}

/// The lines painted on the drawing, in a fixed order.
fn lines(ui: &mut Ui) -> Vec<[i64; 4]> {
    nodes(ui);
    let tenth = |v: f32| (v * 10.0).round() as i64;
    let mut out: Vec<[i64; 4]> = ui
        .shapes
        .iter()
        .filter_map(|c| match &c.shape {
            egui::Shape::LineSegment { points: [a, b], .. } => {
                Some([tenth(a.x), tenth(a.y), tenth(b.x), tenth(b.y)])
            }
            _ => None,
        })
        .collect();
    out.sort_unstable();
    out
}

fn point_at(ui: &mut Ui, x: f64, y: f64) {
    let at = ui.screen([x, y, 0.0]);
    ui.point(at);
    ui.frame(Vec::new(), Vec::new());
}

fn walls(ui: &Ui) -> Vec<Wall> {
    let snapshot = ui.snapshot();
    let storey = spatial::lowest_storey(&snapshot).unwrap();
    spatial::walls(&snapshot, storey.id)
        .iter()
        .filter_map(|w| Wall::from_values(&w.values))
        .collect()
}

/// The least and the most x and y of the wall baselines: width and depth of a rectangle.
fn span(walls: &[Wall]) -> [f64; 2] {
    let of = |k: usize| {
        let all = walls.iter().flat_map(|w| [w.start[k], w.end[k]]);
        all.clone().fold(f64::MIN, f64::max) - all.fold(f64::MAX, f64::min)
    };
    [of(0), of(1)]
}

/// Sets a length of the wall tool through its button and the command line.
fn set(ui: &mut Ui, button: &str, value: &str) {
    press(ui, button);
    ui.line(value);
}

#[test]
fn choosing_a_shape_keeps_the_options_in_effect() {
    let mut ui = wall_tool("keeps");
    set(&mut ui, "Thickness", "0.4");
    set(&mut ui, "Height", "2.2");
    press(&mut ui, "Location line");
    press(&mut ui, "Interior face");
    press(&mut ui, "Rectangle");
    click_model(&mut ui, 0.0, 0.0);
    point_at(&mut ui, -30.0, -20.0);
    type_value(&mut ui, "3.45");
    ui.key(egui::Key::Tab);
    type_value(&mut ui, "4.20");
    ui.key(egui::Key::Enter);
    let made = walls(&ui);
    assert_eq!(made.len(), 4);
    for wall in &made {
        assert!((wall.thickness - 0.4).abs() < 1.0e-9, "{}", wall.thickness);
        assert!((wall.height - 2.2).abs() < 1.0e-9, "{}", wall.height);
        assert_eq!(wall.location, LocationLine::Interior);
    }
    let got = area(&mut ui, [-1.7, -2.1]);
    assert!((got - 14.49).abs() < 1.0e-6, "{got}");
}

#[test]
fn a_click_holds_to_the_typed_value_that_the_preview_shows() {
    let mut ui = wall_tool("typed-click");
    press(&mut ui, "Rectangle");
    click_model(&mut ui, 0.0, 0.0);
    point_at(&mut ui, 20.0, 10.0);
    type_value(&mut ui, "3.5");
    click_model(&mut ui, 40.0, 30.0);
    let [width, depth] = span(&walls(&ui));
    assert!((width - 3.5).abs() < 1.0e-9, "{width}");
    assert!((depth - 30.0).abs() < 0.5, "{depth}");
}

#[test]
fn a_refused_value_stays_in_the_box_with_its_reason() {
    let mut ui = wall_tool("refused");
    press(&mut ui, "Rectangle");
    click_model(&mut ui, 0.0, 0.0);
    point_at(&mut ui, 20.0, 10.0);
    type_value(&mut ui, "0");
    ui.key(egui::Key::Enter);
    assert_eq!(ui.walls(), 0);
    assert!(says(&mut ui, "a side would be shorter than a wall"));
    ui.key(egui::Key::Backspace);
    type_value(&mut ui, "4");
    ui.key(egui::Key::Enter);
    assert_eq!(ui.walls(), 4);
}

#[test]
fn an_impossible_shape_says_why_and_keeps_its_points() {
    let mut ui = wall_tool("impossible");
    press(&mut ui, "Rectangle");
    // A corner radius whose inner face has 2 cm.
    set(&mut ui, "Corner radius", "0.12");
    click_model(&mut ui, 0.0, 0.0);
    point_at(&mut ui, 20.0, 20.0);
    assert!(says(&mut ui, "too tight for this wall"));
    click_model(&mut ui, 20.0, 20.0);
    assert_eq!(ui.walls(), 0);
    assert!(ui.prompt().contains("opposite corner"), "{}", ui.prompt());
    set(&mut ui, "Corner radius", "1");
    click_model(&mut ui, 20.0, 20.0);
    assert_eq!(ui.walls(), 8);
    // A path whose corners cannot take the radius stays with its points at Enter.
    press(&mut ui, "Line");
    press(&mut ui, "Line");
    press(&mut ui, "Line");
    click_model(&mut ui, -40.0, -20.0);
    click_model(&mut ui, -20.0, -20.0);
    click_model(&mut ui, -20.0, -40.0);
    set(&mut ui, "Corner radius", "30");
    ui.key(egui::Key::Enter);
    assert_eq!(ui.walls(), 8);
    set(&mut ui, "Corner radius", "1");
    ui.key(egui::Key::Enter);
    assert_eq!(ui.walls(), 11);
}

#[test]
fn the_arc_keyword_starts_an_arc_by_its_ends_with_a_preview() {
    let mut ui = wall_tool("arc-word");
    click_model(&mut ui, -20.0, 0.0);
    ui.line("arc");
    assert!(way_is(&mut ui, "Arc by ends"));
    click_model(&mut ui, 20.0, 0.0);
    point_at(&mut ui, 0.0, 20.0);
    // A half circle of radius 20 is shown while drawing.
    assert!(says(&mut ui, "R 20"), "{:?}", texts(&mut ui));
    assert!(says(&mut ui, " 180"), "{:?}", texts(&mut ui));
    click_model(&mut ui, 0.0, 20.0);
    let made = walls(&ui);
    assert_eq!(made.len(), 1);
    assert!(
        (made[0].bulge.abs() - 1.0).abs() < 0.02,
        "{}",
        made[0].bulge
    );
}

#[test]
fn a_path_closes_at_its_own_start() {
    let mut ui = wall_tool("closes");
    for _ in 0..2 {
        press(&mut ui, "Line");
    }
    click_model(&mut ui, -20.0, -20.0);
    click_model(&mut ui, 20.0, -20.0);
    click_model(&mut ui, 20.0, 20.0);
    // A few pixels beside the start.
    click_model(&mut ui, -19.0, -19.3);
    assert_eq!(ui.walls(), 3);
}

#[test]
fn close_after_a_shape_and_one_line_is_not_offered() {
    let mut ui = wall_tool("no-close");
    press(&mut ui, "Rectangle");
    click_model(&mut ui, 0.0, 0.0);
    click_model(&mut ui, 20.0, 20.0);
    press(&mut ui, "Line");
    click_model(&mut ui, -40.0, -20.0);
    click_model(&mut ui, -10.0, -20.0);
    assert_eq!(ui.walls(), 5);
    assert!(!says(&mut ui, "Close ("));
    click_model(&mut ui, -10.0, -40.0);
    assert!(says(&mut ui, "Close ("));
}

#[test]
fn a_flip_does_not_mirror_the_preview_of_a_closed_shape() {
    let preview = |name: &str, flip: bool| {
        let mut ui = wall_tool(name);
        press(&mut ui, "Location line");
        press(&mut ui, "Exterior face");
        set(&mut ui, "Thickness", "1");
        // A wall drawn flipped carries the flip on to what is drawn next.
        if flip {
            press(&mut ui, "Flip");
        }
        click_model(&mut ui, -40.0, -30.0);
        click_model(&mut ui, -30.0, -30.0);
        press(&mut ui, "Rectangle");
        click_model(&mut ui, -20.0, -20.0);
        point_at(&mut ui, 20.0, 20.0);
        lines(&mut ui)
    };
    assert_eq!(preview("unflipped", false), preview("flipped", true));
}

#[test]
fn a_shape_says_its_measures_and_its_box_is_there_from_the_first_point() {
    let mut ui = wall_tool("measures");
    press(&mut ui, "Rectangle");
    click_model(&mut ui, 0.0, 0.0);
    point_at(&mut ui, 30.0, 30.0);
    // Width and depth, not the diagonal.
    assert!(says(&mut ui, " m × 30"), "{:?}", texts(&mut ui));
    assert!(says(&mut ui, "Width") && says(&mut ui, "Depth"));
    ui.key(egui::Key::Escape);
    press(&mut ui, "Arc shapes");
    click_model(&mut ui, 0.0, 0.0);
    point_at(&mut ui, 20.0, 0.0);
    assert!(says(&mut ui, "R 20 m"), "{:?}", texts(&mut ui));
    click_model(&mut ui, 20.0, 0.0);
    point_at(&mut ui, 0.0, 30.0);
    assert!(
        says(&mut ui, "90") && says(&mut ui, "Arc length"),
        "{:?}",
        texts(&mut ui)
    );
    // The angle typed: an eighth of the circle.
    ui.key(egui::Key::Tab);
    type_value(&mut ui, "45");
    ui.key(egui::Key::Enter);
    let made = walls(&ui);
    assert_eq!(made.len(), 1);
    let eighth = (std::f64::consts::PI / 16.0).tan();
    assert!(
        (made[0].bulge.abs() - eighth).abs() < 1.0e-9,
        "{}",
        made[0].bulge
    );
}

#[test]
fn values_in_force_are_in_the_prompt_and_an_open_shape_shows_its_outside() {
    let mut ui = wall_tool("in-force");
    press(&mut ui, "Polygon");
    set(&mut ui, "Sides", "8");
    set(&mut ui, "Corner radius", "1");
    assert!(ui.prompt().contains("8 sides"), "{}", ui.prompt());
    assert!(ui.prompt().contains("corner radius 1 m"), "{}", ui.prompt());
    press(&mut ui, "Arc shapes");
    press(&mut ui, "Flip");
    assert!(ui.prompt().contains("flipped"), "{}", ui.prompt());
    // The arrow of the outside is the only solid line of five points: it turns with the flip.
    press(&mut ui, "Arc shapes");
    click_model(&mut ui, -20.0, 0.0);
    click_model(&mut ui, 20.0, 0.0);
    point_at(&mut ui, 0.0, 10.0);
    let flipped = lines(&mut ui);
    press(&mut ui, "Flip");
    point_at(&mut ui, 0.0, 10.0);
    assert_ne!(flipped, lines(&mut ui));
}

#[test]
fn the_buttons_of_the_strip_keep_their_places_and_say_what_they_do() {
    let mut ui = wall_tool("places");
    // The tooltip of a button, once the pointer rests on it.
    let b = nodes(&mut ui)
        .iter()
        .find(|n| n.label() == Some("Rectangle"))
        .and_then(egui::accesskit::Node::bounds)
        .unwrap();
    ui.point(egui::pos2(
        f64::midpoint(b.x0, b.x1) as f32,
        f64::midpoint(b.y0, b.y1) as f32,
    ));
    // The pointer rests for a second: each frame of the harness is a sixtieth of one.
    for _ in 0..60 {
        nodes(&mut ui);
    }
    assert!(says(&mut ui, "Four walls from two opposite corners."));
    let place = |ui: &mut Ui, label: &str| {
        let all = nodes(ui);
        let found = all
            .iter()
            .find(|n| {
                n.role() == egui::accesskit::Role::Button
                    && n.label()
                        .is_some_and(|l| l.split(" (").next() == Some(label))
            })
            .and_then(egui::accesskit::Node::bounds);
        found.unwrap_or_else(|| panic!("no button {label}")).x0
    };
    let names = ["Line", "Rectangle", "Arc shapes", "Thickness", "Top level"];
    let at: Vec<f64> = names.iter().map(|n| place(&mut ui, n)).collect();
    press(&mut ui, "Rectangle");
    for _ in 0..2 {
        assert_eq!(names.map(|n| place(&mut ui, n)).to_vec(), at);
        press(&mut ui, "Line");
    }
    // A path of three points offers Finish and Close after everything else, within the window.
    press(&mut ui, "Line");
    click_model(&mut ui, -20.0, -20.0);
    click_model(&mut ui, 20.0, -20.0);
    click_model(&mut ui, 20.0, 20.0);
    assert_eq!(names.map(|n| place(&mut ui, n)).to_vec(), at);
    assert!(place(&mut ui, "Close") > place(&mut ui, "Join"));
}

#[test]
fn shape_names_and_numbers_are_taken_as_they_are_typed() {
    let mut ui = wall_tool("typed-names");
    ui.line("Path");
    assert!(way_is(&mut ui, "Path"));
    ui.line("circle");
    assert!(way_is(&mut ui, "Circle"));
    // Several characters in one frame, the first a decimal point.
    click_model(&mut ui, 0.0, 0.0);
    point_at(&mut ui, 20.0, 0.0);
    ui.frame(
        [".", "5"].map(|t| egui::Event::Text(t.into())).to_vec(),
        Vec::new(),
    );
    ui.frame(Vec::new(), Vec::new());
    ui.key(egui::Key::Enter);
    let made = walls(&ui);
    assert_eq!(made.len(), 2, "{:?}", texts(&mut ui));
    assert!((span(&made)[0] - 1.0).abs() < 1.0e-9, "{:?}", span(&made));
    // `4, 3` is a point, not a width.
    ui.line("Rectangle");
    click_model(&mut ui, -20.0, -20.0);
    type_value(&mut ui, "4, 3");
    assert!(!says(&mut ui, "Enter a number"), "{:?}", texts(&mut ui));
    ui.key(egui::Key::Enter);
    let made = walls(&ui);
    assert_eq!(made.len(), 6);
    assert!(
        made.iter()
            .any(|w| w.end == [4.0, 3.0] || w.start == [4.0, 3.0])
    );
}

#[test]
fn turkish_shape_names_are_understood() {
    let mut ui = wall_tool("turkish-names");
    ui.localizer = archbuilder::localizer(&["tr-TR".to_owned()]).unwrap();
    ui.language = "tr";
    ui.frame(Vec::new(), Vec::new());
    ui.line("DAİRE");
    assert!(way_is(&mut ui, "Daire"), "{:?}", texts(&mut ui));
    ui.line("dikdörtgen");
    assert!(way_is(&mut ui, "Dikdörtgen"), "{:?}", texts(&mut ui));
}

#[test]
fn escape_and_undo_step_back_one_point() {
    let mut ui = wall_tool("steps-back");
    for _ in 0..2 {
        press(&mut ui, "Line");
    }
    click_model(&mut ui, -20.0, -20.0);
    click_model(&mut ui, 20.0, -20.0);
    // The preview stays right after a click: the pointer is on the last point.
    let after_click = lines(&mut ui);
    click_model(&mut ui, 20.0, 20.0);
    assert!(lines(&mut ui).len() > after_click.len());
    ui.key(egui::Key::Escape);
    ui.key(egui::Key::Enter);
    assert_eq!(ui.walls(), 1);
    // Ctrl+Z with the box open drops the point and closes the box.
    press(&mut ui, "Rectangle");
    click_model(&mut ui, 0.0, 0.0);
    type_value(&mut ui, "3");
    ui.menu("app.edit.undo");
    assert!(ui.prompt().contains("specify a corner"), "{}", ui.prompt());
    assert!(!says(&mut ui, "Width"));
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
    press(&mut ui, "Line");
    assert!(way_is(&mut ui, "Single lines"));
    click_model(&mut ui, -4.0, 3.0);
    click_model(&mut ui, -2.0, 3.0);
    click_model(&mut ui, 2.0, 3.0);
    click_model(&mut ui, 4.0, 3.0);
    assert_eq!(ui.walls(), 2);
    // A path: every click a corner, Enter draws it as one step.
    press(&mut ui, "Line");
    click_model(&mut ui, -40.0, -20.0);
    click_model(&mut ui, 0.0, -20.0);
    click_model(&mut ui, 0.0, -50.0);
    assert_eq!(ui.walls(), 2);
    ui.key(egui::Key::Enter);
    assert_eq!(ui.walls(), 4);
    // The tool is still there, on the path.
    assert!(way_is(&mut ui, "Path"));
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
    press(&mut ui, "Arc shapes");
    press(&mut ui, "Arc shapes");
    // One click: the arc leaves the wall just drawn.
    click_model(&mut ui, 20.0, 20.0);
    assert_eq!(ui.walls(), 2);
    press(&mut ui, "Arc shapes");
    press(&mut ui, "Arc shapes");
    press(&mut ui, "Arc shapes");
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

#[test]
fn a_picked_face_puts_a_wall_against_it_and_an_empty_pick_only_says_so() {
    let mut ui = wall_tool("picks");
    ui.run(
        "archbuilder.floor.create",
        json!({"points": [[-20.0, -10.0], [20.0, -10.0], [20.0, 10.0], [-20.0, 10.0]]}),
    );
    press(&mut ui, "Pick");
    press(&mut ui, "Pick");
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
    // Center arc, arc by ends, tangent arc, rounded corner.
    for _ in 0..4 {
        press(&mut ui, "Arc shapes");
    }
    click_model(&mut ui, 10.0, 0.0);
    assert_eq!(walls(&ui).len(), 2);
    click_model(&mut ui, 0.0, 10.0);
    let made = walls(&ui);
    assert_eq!(made.len(), 3);
    let arc = made.iter().find_map(Wall::arc).unwrap();
    assert!((arc.radius - 1.0).abs() < 1.0e-9, "{arc:?}");
}

#[test]
fn the_strip_of_a_path_fits_the_window_in_both_languages() {
    for (name, language, way) in [("fits-en", "en", "Path"), ("fits-tr", "tr", "Yol")] {
        let mut ui = wall_tool(name);
        if language == "tr" {
            ui.localizer = archbuilder::localizer(&["tr-TR".to_owned()]).unwrap();
            ui.language = language;
            ui.frame(Vec::new(), Vec::new());
        }
        // The line button's ways go on to the path.
        ui.line(way);
        click_model(&mut ui, -20.0, -20.0);
        click_model(&mut ui, 20.0, -20.0);
        click_model(&mut ui, 20.0, 20.0);
        // The way in use is the last thing in the strip.
        let right = nodes(&mut ui)
            .iter()
            .filter(|n| n.role() != egui::accesskit::Role::Button)
            .filter(|n| n.label().or_else(|| n.value()) == Some(way))
            .filter_map(egui::accesskit::Node::bounds)
            .map(|b| b.x1)
            .fold(0.0, f64::max);
        assert!(right > 0.0 && right <= 1280.0, "{language}: {right}");
    }
}

#[test]
fn a_comma_in_the_value_box_marks_decimals_in_both_languages() {
    for (language, location, interior) in [
        ("en-US", "Location line", "Interior face"),
        ("tr-TR", "Konum çizgisi", "İç yüz"),
    ] {
        let mut ui = wall_tool(&format!("a23-comma-{language}"));
        ui.localizer = archbuilder::localizer(&[language.to_owned()]).unwrap();
        ui.language = language.split('-').next().unwrap();
        ui.frame(Vec::new(), Vec::new());
        ui.line(if language == "tr-TR" {
            "dikdörtgen"
        } else {
            "rectangle"
        });
        press(&mut ui, location);
        press(&mut ui, interior);
        click_model(&mut ui, 0.0, 0.0);
        point_at(&mut ui, 30.0, 20.0);
        type_value(&mut ui, "3,45");
        assert!(says(&mut ui, "= 3"), "{language}: {:?}", texts(&mut ui));
        ui.key(egui::Key::Tab);
        type_value(&mut ui, "4,20");
        ui.key(egui::Key::Enter);
        assert_eq!(ui.walls(), 4, "{language}");
        let got = area(&mut ui, [1.7, 2.1]);
        assert!((got - 14.49).abs() < 1.0e-6, "{language}: {got}");
    }
}

#[test]
fn a_point_typed_with_a_semicolon_is_a_corner_in_turkish() {
    let mut ui = wall_tool("point-semicolon");
    ui.localizer = archbuilder::localizer(&["tr-TR".to_owned()]).unwrap();
    ui.language = "tr";
    ui.frame(Vec::new(), Vec::new());
    ui.line("dikdörtgen");
    click_model(&mut ui, 0.0, 0.0);
    type_value(&mut ui, "3,5;4,2");
    ui.key(egui::Key::Enter);
    let made = walls(&ui);
    assert_eq!(made.len(), 4, "{:?}", texts(&mut ui));
    assert!((span(&made)[0] - 3.5).abs() < 1.0e-9 && (span(&made)[1] - 4.2).abs() < 1.0e-9);
}

#[test]
fn an_impossible_typed_value_warns_and_a_placed_one_is_forgotten() {
    let mut ui = wall_tool("typed-refused");
    ui.line("center arc");
    click_model(&mut ui, 0.0, 0.0);
    click_model(&mut ui, 4.0, 0.0);
    point_at(&mut ui, 0.0, 4.0);
    type_value(&mut ui, "200");
    assert!(
        says(&mut ui, "angle of a curved wall"),
        "{:?}",
        texts(&mut ui)
    );
    ui.key(egui::Key::Escape);
    // A shape placed by a typed radius leaves nothing typed: one Escape ends the tool.
    ui.line("circle");
    click_model(&mut ui, 0.0, 0.0);
    point_at(&mut ui, 20.0, 0.0);
    type_value(&mut ui, "3");
    ui.key(egui::Key::Enter);
    assert_eq!(ui.walls(), 2);
    ui.key(egui::Key::Escape);
    assert_eq!(ui.prompt(), "Command");
}

#[test]
fn an_option_button_keeps_the_typed_value() {
    let mut ui = wall_tool("typed-option");
    press(&mut ui, "Rectangle");
    click_model(&mut ui, 0.0, 0.0);
    point_at(&mut ui, 30.0, 20.0);
    type_value(&mut ui, "3");
    press(&mut ui, "Location line");
    press(&mut ui, "Interior face");
    point_at(&mut ui, 30.0, 20.0);
    ui.key(egui::Key::Tab);
    type_value(&mut ui, "4");
    ui.key(egui::Key::Enter);
    let made = walls(&ui);
    assert_eq!(made.len(), 4);
    // The baselines on the interior face have the typed width.
    assert!((span(&made)[0] - 3.0).abs() < 1.0e-9, "{:?}", span(&made));
    assert!(made.iter().all(|w| w.location == LocationLine::Interior));
}

/// A floor 40 by 20 about the origin and the pick tool against faces.
fn picking_faces(name: &str) -> (Ui, arc_base::ObjectId) {
    let mut ui = wall_tool(name);
    ui.run(
        "archbuilder.floor.create",
        json!({"points": [[-20.0, -10.0], [20.0, -10.0], [20.0, 10.0], [-20.0, 10.0]]}),
    );
    let floor = spatial::objects(&ui.snapshot(), types::FLOOR)[0].id;
    press(&mut ui, "Pick");
    press(&mut ui, "Pick");
    (ui, floor)
}

#[test]
fn a_carried_flip_leaves_a_wall_against_a_face_outside_the_body() {
    let mut ui = wall_tool("pick-flip");
    ui.run(
        "archbuilder.floor.create",
        json!({"points": [[-20.0, -10.0], [20.0, -10.0], [20.0, 10.0], [-20.0, 10.0]]}),
    );
    // A flipped wall, far from the floor, leaves its flip behind.
    click_model(&mut ui, -20.0, 30.0);
    press(&mut ui, "Flip");
    click_model(&mut ui, 20.0, 30.0);
    ui.key(egui::Key::Escape);
    ui.menu("archbuilder.wall.create");
    press(&mut ui, "Pick");
    press(&mut ui, "Pick");
    point_at(&mut ui, 0.0, -9.0);
    click_model(&mut ui, 0.0, -9.0);
    let made = walls(&ui);
    assert_eq!(made.len(), 2);
    let against = made.iter().find(|w| w.start[1] < 0.0).unwrap();
    let outline = against.plain_footprint();
    assert!(
        outline.iter().all(|c| c[1] >= -10.0 - 1.0e-9),
        "{outline:?}"
    );
}

#[test]
fn a_pick_names_no_location_line_and_refuses_a_second_wall_on_the_first() {
    let (mut ui, _) = picking_faces("pick-twice");
    ui.height = 852.0;
    ui.frame(Vec::new(), Vec::new());
    assert!(!ui.prompt().contains(", line "), "{}", ui.prompt());
    click_model(&mut ui, 0.0, 0.0);
    assert!(says(&mut ui, "mass or column"), "{:?}", texts(&mut ui));
    click_model(&mut ui, 0.0, -9.0);
    assert_eq!(ui.walls(), 1);
    // No length or angle from the pick to the pointer.
    point_at(&mut ui, 10.0, 5.0);
    assert!(!says(&mut ui, "°"), "{:?}", texts(&mut ui));
    // The same click again, and one inside the wall just placed.
    click_model(&mut ui, 0.0, -9.0);
    assert_eq!(ui.walls(), 1);
    assert!(says(&mut ui, "already stands"), "{:?}", texts(&mut ui));
    click_model(&mut ui, 4.0, -9.92);
    assert_eq!(ui.walls(), 1);
    // Undone, the same click places it again.
    ui.menu("app.edit.undo");
    assert_eq!(ui.walls(), 0);
    click_model(&mut ui, 0.0, -9.0);
    assert_eq!(ui.walls(), 1);
}

#[test]
fn a_pick_passes_over_what_the_view_hides() {
    let (mut ui, floor) = picking_faces("pick-hidden");
    ui.select(&[floor]);
    ui.invoke(archbuilder::shortcuts::ui::HIDE, json!({}));
    ui.menu("archbuilder.wall.create");
    press(&mut ui, "Pick");
    press(&mut ui, "Pick");
    point_at(&mut ui, 0.0, -9.0);
    click_model(&mut ui, 0.0, -9.0);
    assert!(walls(&ui).is_empty());
}

/// The radii of the arc walls, smallest first.
fn radii(ui: &Ui) -> Vec<f64> {
    let mut radii: Vec<f64> = walls(ui)
        .iter()
        .filter_map(Wall::arc)
        .map(|a| (a.radius * 1000.0).round() / 1000.0)
        .collect();
    radii.sort_by(f64::total_cmp);
    radii
}

#[test]
fn a_rounded_corner_in_a_plan_keeps_its_radius_and_after_a_refusal_its_first_click() {
    let mut ui = wall_tool("fillet-plan");
    ui.run(
        "archbuilder.wall.draw",
        json!({"shape": "path", "points": [[20.0, 0.0], [0.0, 0.0], [0.0, 20.0], [20.0, 20.0]]}),
    );
    // The drawing of the plan is never built here: the walls are picked all the same.
    ui.invoke(
        archbuilder::shortcuts::ui::OPEN_VIEW,
        json!({"view": "plan"}),
    );
    // Center arc, arc by ends, tangent arc, rounded corner.
    for _ in 0..4 {
        press(&mut ui, "Arc shapes");
    }
    let prompt = ui.prompt();
    assert!(
        prompt.contains("corner radius") && !prompt.contains("thickness"),
        "{prompt}"
    );

    // Too large for the walls: the reason is said before the second click, the first one stays.
    point_at(&mut ui, 5.0, 5.0);
    type_value(&mut ui, "50");
    ui.key(egui::Key::Enter);
    click_model(&mut ui, 10.0, 0.0);
    click_model(&mut ui, 0.0, 10.0);
    assert_eq!(walls(&ui).len(), 3);

    // With a radius that fits, the second wall alone finishes the corner.
    type_value(&mut ui, "2");
    ui.key(egui::Key::Enter);
    click_model(&mut ui, 0.0, 10.0);
    assert_eq!(radii(&ui), [2.0]);
    // The next corner takes the same radius.
    click_model(&mut ui, 0.0, 10.0);
    click_model(&mut ui, 10.0, 20.0);
    assert_eq!(radii(&ui), [2.0, 2.0]);
    assert_eq!(walls(&ui).len(), 5);
}
