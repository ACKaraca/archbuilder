//! The Annotate tab's commands through the windowed shell: the wall dimension asks for a wall, runs
//! in the plan view and is drawn as overlays; the text note asks for a point and a text.

#![allow(clippy::unwrap_used, clippy::panic, reason = "tests")]

mod common;

use archbuilder::annotation_view;
use archbuilder_commands::annotation::{TAG, TEXT, WALL_DIMENSION};
use archbuilder_model::spatial;
use archbuilder_model::types::{ANNOTATION, PLAN_VIEW, WALL};
use common::Ui;
use serde_json::json;

#[test]
fn the_wall_dimension_button_asks_for_a_wall_and_the_chain_is_drawn() {
    let mut ui = Ui::new("annotation-wall");
    ui.draw_walls();
    ui.line(WALL_DIMENSION);
    assert!(ui.prompt().contains("click a wall"), "{}", ui.prompt());
    let tab = ui.app.active().unwrap();
    let snapshot = ui.app.tab(tab).unwrap().document().snapshot();
    let wall = spatial::objects(&snapshot, WALL)[0].id;
    ui.invoke(WALL_DIMENSION, json!({"wall": wall.to_string()}));
    assert_eq!(ui.count(ANNOTATION), 1);
    let snapshot = ui.app.tab(tab).unwrap().document().snapshot();
    let view = spatial::objects(&snapshot, PLAN_VIEW)[0].id;
    let overlays = annotation_view::overlays(&snapshot, view, '.');
    // The dimension line, its extension lines and ticks, and the value of the one segment.
    assert!(overlays.len() >= 3, "{}", overlays.len());
    assert!(
        format!("{overlays:?}").contains("text: \"4 m\""),
        "{overlays:?}"
    );
}

#[test]
fn the_text_note_and_tag_buttons_ask_for_their_input() {
    let mut ui = Ui::new("annotation-text");
    ui.line(TEXT);
    assert!(
        ui.prompt().contains("where the text starts"),
        "{}",
        ui.prompt()
    );
    // The click in the viewport is the point; the text is typed next.
    ui.frame(
        vec![arc_ui::egui::Event::PointerMoved(arc_ui::egui::pos2(
            300.0, 420.0,
        ))],
        Vec::new(),
    );
    ui.click_viewport();
    assert!(ui.prompt().contains("type the text"), "{}", ui.prompt());
    ui.line("Kitchen wall to be rebuilt");
    assert_eq!(ui.count(ANNOTATION), 1);
    ui.line(TAG);
    // The tag tool takes any element, not only a door or a window.
    assert!(ui.prompt().contains("click an element"), "{}", ui.prompt());
}

#[test]
fn the_dimension_button_hover_and_clicks_end_in_a_dimension_with_anchors() {
    let mut ui = Ui::new("annotation-dimension");
    // The button starts the tool, which asks for the first point.
    ui.menu(archbuilder_commands::annotation::DIMENSION);
    assert!(ui.prompt().contains("first point"), "{}", ui.prompt());
    let click = |ui: &mut Ui, x: f32, y: f32| {
        // A move first, as a hover, then the click.
        ui.frame(
            vec![arc_ui::egui::Event::PointerMoved(arc_ui::egui::pos2(x, y))],
            Vec::new(),
        );
        ui.frame(common::click_at(arc_ui::egui::pos2(x, y)), Vec::new());
        ui.frame(Vec::new(), Vec::new());
    };
    click(&mut ui, 300.0, 420.0);
    assert!(ui.prompt().contains("second point"), "{}", ui.prompt());
    click(&mut ui, 500.0, 420.0);
    assert!(
        ui.prompt().contains("dimension line goes"),
        "{}",
        ui.prompt()
    );
    assert_eq!(ui.count(ANNOTATION), 0);
    click(&mut ui, 400.0, 500.0);
    assert_eq!(ui.count(ANNOTATION), 1);
    let tab = ui.app.active().unwrap();
    let snapshot = ui.app.tab(tab).unwrap().document().snapshot();
    let made = spatial::objects(&snapshot, ANNOTATION);
    let a = archbuilder_model::annotation::Annotation::from_values(&made[0].values).unwrap();
    assert_eq!(a.kind, archbuilder_model::annotation::Kind::Dimension);
    assert_eq!(a.anchors.len(), 2);
    // Escape ends the tool.
    ui.key(arc_ui::egui::Key::Escape);
    ui.key(arc_ui::egui::Key::Escape);
    assert!(!ui.prompt().contains("point"), "{}", ui.prompt());
}
