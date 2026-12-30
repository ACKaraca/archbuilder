//! The plan range window and picking a work plane in the viewport.

#![allow(clippy::unwrap_used, clippy::panic, reason = "tests")]

mod common;

use arc_ui::Intent;
use archbuilder::shortcuts::ui;
use archbuilder_model::{datum, plan_range, view};
use common::Ui;

fn is_set(ui: &Ui) -> bool {
    let tab = ui.app.active().unwrap();
    let snapshot = ui.app.tab(tab).unwrap().document().snapshot();
    view::all(&snapshot).iter().any(|v| plan_range::is_set(v))
}

#[test]
fn ok_in_the_plan_range_window_sets_the_range_of_the_open_plan() {
    let mut ui = Ui::new("plan-range");
    let tab = ui.app.active().unwrap();
    let snapshot = ui.app.tab(tab).unwrap().document().snapshot();
    let plan = view::all(&snapshot)[0].id.to_string();
    let open = Intent::new(ui::OPEN_VIEW).with("view", plan.clone());
    ui.frame(Vec::new(), vec![open]);
    ui.frame(
        Vec::new(),
        vec![Intent::new(ui::PLAN_RANGE).with("view", plan)],
    );
    ui.frame(Vec::new(), Vec::new());
    ui.frame(Vec::new(), Vec::new());
    let nodes = ui.frame(Vec::new(), Vec::new());
    let ok = nodes
        .iter()
        .find(|n| n.role() == arc_ui::egui::accesskit::Role::Button && n.label() == Some("OK"));
    let labels: Vec<_> = nodes
        .iter()
        .filter_map(|n| n.label().map(str::to_owned))
        .collect();
    let at = common::center(ok.unwrap_or_else(|| panic!("{labels:?}")));
    assert!(!is_set(&ui));
    ui.frame(common::click_at(at), Vec::new());
    ui.frame(Vec::new(), Vec::new());
    assert!(is_set(&ui));
}

#[test]
fn a_click_on_a_face_sets_the_work_plane_of_the_open_plan_and_shows_it() {
    let mut ui = Ui::new("pick-face");
    let tab = ui.app.active().unwrap();
    let snapshot = ui.app.tab(tab).unwrap().document().snapshot();
    let plan = view::all(&snapshot)[0].clone();
    let storey = plan.header.owner.unwrap();
    let floor = Intent::new("archbuilder.floor.create")
        .with("storey", storey.to_string())
        .with(
            "points",
            serde_json::json!([[-60.0, -60.0], [60.0, -60.0], [60.0, 60.0], [-60.0, 60.0]]),
        );
    let open = Intent::new(ui::OPEN_VIEW).with("view", plan.id.to_string());
    ui.frame(Vec::new(), vec![open]);
    ui.frame(Vec::new(), vec![floor]);
    ui.frame(Vec::new(), Vec::new());
    ui.line("pickface");
    ui.click_viewport();
    ui.frame(Vec::new(), Vec::new());
    let snapshot = ui.app.tab(tab).unwrap().document().snapshot();
    let building = archbuilder_model::spatial::buildings(&snapshot)[0].id;
    assert!(datum::shown_in(&snapshot, plan.id, building).is_some());
}
