//! The component list: an unknown family type is refused at the prompt, and a choice of the
//! list loads the library family and asks for its point.

#![allow(clippy::unwrap_used, clippy::panic, reason = "test code")]

mod common;

use archbuilder::component_picker;
use archbuilder_commands::family_project::COMPONENT_PLACE;
use archbuilder_model::types::{COMPONENT, FAMILY};
use common::Ui;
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
