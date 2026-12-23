//! The properties panel keeps what it shows of a selection, and drops it when it goes stale.
#![allow(clippy::unwrap_used, reason = "test code")]

mod common;

use archbuilder_model::{cleanup, spatial, types::WALL};
use serde_json::json;

/// How many fields and labels of the window read `text`.
fn reading(ui: &mut common::Ui, text: &str) -> usize {
    ui.frame(Vec::new(), Vec::new())
        .iter()
        .filter_map(|n| n.value().or_else(|| n.label()))
        .filter(|shown| *shown == text)
        .count()
}

#[test]
fn the_panel_follows_the_document_and_a_volume_that_arrives_later() {
    let mut ui = common::Ui::new("held");
    ui.draw_walls();
    let tab = ui.app.active().unwrap();
    let snapshot = ui.app.tab(tab).unwrap().document().snapshot();
    let walls: Vec<_> = spatial::objects(&snapshot, WALL)
        .iter()
        .map(|w| w.id)
        .collect();
    ui.menu(archbuilder::shortcuts::ui::SELECT_ALL);
    assert_eq!(ui.selected(), 4);
    let waiting = reading(&mut ui, "\u{2026}");

    // The layers arrive without a change of the document.
    let snapshot = ui.app.tab(tab).unwrap().document().snapshot();
    let object = spatial::get(&snapshot, walls[0]).unwrap();
    assert!(cleanup::wall_net_volume(&snapshot, &object).is_some());
    ui.frame(Vec::new(), Vec::new());
    assert_eq!(reading(&mut ui, "\u{2026}"), waiting - 1);

    // A change of the document shows at once.
    assert_eq!(reading(&mut ui, "4.5"), 0);
    ui.invoke(
        "archbuilder.property.set",
        json!({"objects": walls, "field": "height", "value": 4.5}),
    );
    ui.frame(Vec::new(), Vec::new());
    assert!(reading(&mut ui, "4.5") > 0);
}
