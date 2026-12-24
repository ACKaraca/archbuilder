//! The radius, angle and arc length rows of a curved wall in the properties panel (scenario A16).

#![allow(clippy::unwrap_used, reason = "tests")]

mod common;

use arc_ui::egui;
use archbuilder_model::spatial;
use common::Ui;
use serde_json::json;

fn shown(ui: &mut Ui, label: &str) -> bool {
    ui.frame(Vec::new(), Vec::new());
    ui.frame(Vec::new(), Vec::new())
        .iter()
        .any(|n: &egui::accesskit::Node| {
            n.label().is_some_and(|l| l == label) || n.value().is_some_and(|v| v == label)
        })
}

#[test]
fn only_a_curved_wall_shows_the_rows_of_its_circle() {
    let mut ui = Ui::new("arcrows");
    ui.invoke(
        "archbuilder.wall.create",
        json!({"start": [0.0, 0.0], "end": [4.0, 0.0]}),
    );
    ui.invoke(
        "archbuilder.wall.create",
        json!({"start": [0.0, 6.0], "end": [4.0, 6.0], "through": [2.0, 4.0]}),
    );
    let snapshot = ui.snapshot();
    let storey = spatial::lowest_storey(&snapshot).unwrap();
    let walls = spatial::walls(&snapshot, storey.id);
    let curved = |id| {
        let object = spatial::get(&snapshot, id).unwrap();
        archbuilder_model::wall::Wall::from_values(&object.values)
            .unwrap()
            .is_arc()
    };
    for wall in walls {
        ui.select(&[wall.id]);
        for label in ["Radius", "Arc angle", "Arc length"] {
            assert_eq!(shown(&mut ui, label), curved(wall.id), "{label}");
        }
    }
}
