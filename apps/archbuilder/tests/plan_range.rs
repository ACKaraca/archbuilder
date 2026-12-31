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
fn the_browser_menu_opens_the_window_and_ok_keeps_the_older_underlay() {
    let mut ui = Ui::new("range-menu");
    let tab = ui.app.active().unwrap();
    let snapshot = ui.app.tab(tab).unwrap().document().snapshot();
    let plan = view::all(&snapshot)[0].id;
    ui.invoke(ui::OPEN_VIEW, serde_json::json!({"view": plan.to_string()}));
    ui.invoke(
        "archbuilder.view.set",
        serde_json::json!({"view": plan.to_string(), "field": "underlay", "value": true}),
    );
    // The window takes its size in its first frames.
    let settle = |ui: &mut Ui| {
        let mut nodes = Vec::new();
        for _ in 0..3 {
            nodes = ui.frame(Vec::new(), Vec::new());
        }
        nodes
    };
    let at = |ui: &mut Ui, label: &str| {
        let nodes = settle(ui);
        let found: Vec<_> = nodes.iter().filter(|n| n.label() == Some(label)).collect();
        assert!(!found.is_empty(), "no {label}");
        found.iter().map(|n| common::center(n)).collect::<Vec<_>>()
    };
    // The plan's row in the project browser, among the other places that name the storey.
    let mut entry = None;
    for row in at(&mut ui, "Ground Floor") {
        ui.point(row);
        ui.button(row, arc_ui::egui::PointerButton::Secondary, true);
        ui.button(row, arc_ui::egui::PointerButton::Secondary, false);
        let nodes = settle(&mut ui);
        entry = nodes
            .iter()
            .find(|n| n.label() == Some("Plan Range…"))
            .map(common::center);
        if entry.is_some() {
            break;
        }
    }
    let entry = entry.expect("the menu of a plan");
    ui.frame(common::click_at(entry), Vec::new());
    let ok = at(&mut ui, "OK")[0];
    ui.frame(common::click_at(ok), Vec::new());
    settle(&mut ui);
    let snapshot = ui.app.tab(tab).unwrap().document().snapshot();
    assert!(is_set(&ui));
    let object = archbuilder_model::spatial::get(&snapshot, plan).unwrap();
    assert!(view::settings_of(&snapshot, &object).unwrap().underlay);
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
    // A slab of the storey above, which the plan does not show.
    let storeys = archbuilder_model::spatial::storeys(
        &snapshot,
        archbuilder_model::spatial::buildings(&snapshot)[0].id,
    );
    let level = archbuilder_model::spatial::storey_elevation(
        &snapshot,
        &archbuilder_model::spatial::get(&snapshot, storey).unwrap(),
    );
    let upper = storeys
        .iter()
        .find(|s| s.elevation() > level + 1.0)
        .unwrap();
    let above = Intent::new("archbuilder.floor.create")
        .with("storey", upper.storey.id.to_string())
        .with(
            "points",
            serde_json::json!([[-60.0, -60.0], [60.0, -60.0], [60.0, 60.0], [-60.0, 60.0]]),
        );
    ui.frame(Vec::new(), vec![above]);
    ui.frame(Vec::new(), Vec::new());
    ui.line("pickface");
    ui.click_viewport();
    ui.frame(Vec::new(), Vec::new());
    let snapshot = ui.app.tab(tab).unwrap().document().snapshot();
    let building = archbuilder_model::spatial::buildings(&snapshot)[0].id;
    let plane = datum::shown_in(&snapshot, plan.id, building).unwrap();
    assert!(plane.origin[2] < level + 1.0, "{:?}", plane.origin);
}
