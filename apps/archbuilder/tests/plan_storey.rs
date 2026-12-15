//! The storey new elements go to: the plan view that is open chooses it (and the status line
//! follows), the selection in the project tree does when no plan is open, else the lowest storey.

#![allow(clippy::unwrap_used, clippy::panic, reason = "tests")]

mod common;

use arc_base::ObjectId;
use arc_ui::Intent;
use archbuilder::shortcuts::ui;
use archbuilder_model::spatial;
use archbuilder_model::types::WALL;
use common::Ui;
use serde_json::json;

/// The storeys of the first building, lowest first, as (identifier, name).
fn storeys(ui: &Ui) -> Vec<(ObjectId, String)> {
    let tab = ui.app.active().unwrap();
    let snapshot = ui.app.tab(tab).unwrap().document().snapshot();
    let building = spatial::buildings(&snapshot)[0].id;
    spatial::storeys(&snapshot, building)
        .into_iter()
        .map(|s| {
            let name = archbuilder_model::types::text(&s.storey.values, 0)
                .unwrap_or_default()
                .to_owned();
            (s.storey.id, name)
        })
        .collect()
}

/// The storeys that own the walls, one entry per wall.
fn wall_storeys(ui: &Ui) -> Vec<ObjectId> {
    let tab = ui.app.active().unwrap();
    let snapshot = ui.app.tab(tab).unwrap().document().snapshot();
    spatial::objects(&snapshot, WALL)
        .into_iter()
        .filter_map(|w| w.header.owner)
        .collect()
}

/// A rectangle of four walls from `x`, typed.
fn rectangle(ui: &mut Ui, x: u32) {
    ui.line("wall");
    for point in [(0, 0), (4, 0), (4, 3), (0, 3), (0, 0)] {
        ui.line(&format!("{},{}", x + point.0, point.1));
    }
    ui.key(arc_ui::egui::Key::Escape);
}

#[test]
fn the_open_plan_chooses_the_storey_of_new_walls_else_the_selection() {
    let mut ui = Ui::new("plan-storey");
    ui.invoke("archbuilder.storey.add", json!({}));
    let found = storeys(&ui);
    let ((lowest, lowest_name), (upper, upper_name)) = (found[0].clone(), found[1].clone());
    let open = |ui: &mut Ui, intent: Intent| ui.frame(Vec::new(), vec![intent]);

    // The plan of the upper storey is open: its walls, and the status line follows.
    open(
        &mut ui,
        Intent::new(ui::OPEN_VIEW).with("storey", upper.to_string()),
    );
    rectangle(&mut ui, 0);
    assert_eq!(wall_storeys(&ui), vec![upper; 4]);
    let said = ui.labels();
    assert!(said.contains(&format!("Storey: {upper_name}")), "{said}");

    // No plan open: the storey of the selection (upper walls) decides, not the lowest storey.
    open(&mut ui, Intent::new(ui::OPEN_VIEW).with("view", "3d"));
    ui.menu(ui::SELECT_ALL);
    rectangle(&mut ui, 10);
    assert_eq!(wall_storeys(&ui), vec![upper; 8]);

    // The plan of the lowest storey wins over the same selection.
    open(
        &mut ui,
        Intent::new(ui::OPEN_VIEW).with("storey", lowest.to_string()),
    );
    rectangle(&mut ui, 20);
    assert_eq!(
        wall_storeys(&ui).iter().filter(|s| **s == lowest).count(),
        4
    );
    let said = ui.labels();
    assert!(said.contains(&format!("Storey: {lowest_name}")), "{said}");
}
