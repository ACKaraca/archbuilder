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
    ui.line("1,2");
    assert!(ui.prompt().contains("type the text"), "{}", ui.prompt());
    ui.line("Kitchen wall to be rebuilt");
    assert_eq!(ui.count(ANNOTATION), 1);
    ui.line(TAG);
    assert!(ui.prompt().contains("door or a window"), "{}", ui.prompt());
}
