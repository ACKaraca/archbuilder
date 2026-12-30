//! The plan range window: OK sets the planes in one step.

#![allow(clippy::unwrap_used, clippy::panic, reason = "tests")]

mod common;

use arc_ui::Intent;
use archbuilder::shortcuts::ui;
use archbuilder_model::{plan_range, view};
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
    let ok = nodes.iter().find(|n| {
        n.role() == arc_ui::egui::accesskit::Role::Button && n.label() == Some("OK")
    });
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
