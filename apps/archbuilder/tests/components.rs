//! The component list: an unknown family type is refused at the prompt, and a choice of the
//! list loads the library family and asks for its point.

#![allow(clippy::unwrap_used, clippy::panic, reason = "test code")]

mod common;

use archbuilder::component_picker;
use archbuilder_commands::family_project::COMPONENT_PLACE;
use archbuilder_model::types::{COMPONENT, FAMILY};
use common::{Ui, center, click_at};
use serde_json::json;

#[test]
fn an_unknown_type_is_refused_at_the_prompt_and_a_choice_places() {
    let mut ui = Ui::new("component-list");
    ui.line(COMPONENT_PLACE);
    let asked = ui.prompt();
    ui.line("throne");
    assert!(
        ui.labels().contains("No family type is named"),
        "{}",
        ui.labels()
    );
    assert_eq!(ui.prompt(), asked);
    let tab = ui.app.active().unwrap();
    let snapshot = ui.app.tab(tab).unwrap().document().snapshot();
    let found = component_picker::entries(&snapshot, false, "double bed");
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].param, "library:bed_double");
    ui.invoke(COMPONENT_PLACE, json!({"type": found[0].param}));
    assert_eq!(ui.count(FAMILY), 1);
    ui.line("1,1");
    assert_eq!(ui.count(COMPONENT), 1);
}

/// The real path: the row of the list is clicked, the point is typed, the document is saved.
#[test]
fn a_clicked_row_asks_for_the_point_places_and_leaves_save_working() {
    let mut ui = Ui::new("component-click");
    ui.line(COMPONENT_PLACE);
    let nodes = ui.frame(Vec::new(), Vec::new());
    let row = nodes
        .iter()
        .find(|n| n.label() == Some("Double bed"))
        .unwrap();
    ui.frame(click_at(center(row)), Vec::new());
    ui.frame(Vec::new(), Vec::new());
    ui.frame(Vec::new(), Vec::new());
    assert_eq!(ui.count(FAMILY), 1, "{}", ui.labels());
    ui.line("1,1");
    assert_eq!(ui.count(COMPONENT), 1, "{}", ui.labels());
    ui.key(arc_ui::egui::Key::Escape);
    let file =
        std::env::temp_dir().join(format!("ab-component-click-{}.archb", std::process::id()));
    let _ = std::fs::remove_file(&file);
    ui.line(&format!("app.file.save_as path={}", file.display()));
    assert!(file.exists(), "{}", ui.labels());
    let _ = std::fs::remove_file(&file);
}
