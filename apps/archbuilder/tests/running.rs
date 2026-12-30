//! The palette and the ribbon tab while a tool runs: what the next element gets.

#![allow(
    clippy::unwrap_used,
    clippy::panic,
    clippy::cast_possible_truncation,
    reason = "tests"
)]

mod common;

use arc_ui::egui;
use archbuilder_model::spatial;
use archbuilder_model::wall::{LocationLine, Wall};
use common::{Ui, click_at};

fn wall_tool(name: &str) -> Ui {
    let mut ui = Ui::new(name);
    arc_app::shell::platform::install_fonts(ui.ctx());
    ui.menu("archbuilder.wall.create");
    ui.frame(Vec::new(), Vec::new());
    ui
}

fn click_model(ui: &mut Ui, x: f64, y: f64) {
    let at = ui.screen([x, y, 0.0]);
    ui.point(at);
    ui.frame(click_at(at), Vec::new());
    ui.frame(Vec::new(), Vec::new());
}

/// Every label and value of the window's accessibility tree.
fn texts(ui: &mut Ui) -> String {
    ui.frame(Vec::new(), Vec::new())
        .iter()
        .filter_map(|n| n.label().or_else(|| n.value()).map(str::to_owned))
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn the_ribbon_offers_every_shape_of_the_wall_tool() {
    let mut ui = wall_tool("running-ribbon");
    for _ in 0..3 {
        ui.frame(Vec::new(), Vec::new());
    }
    let said = texts(&mut ui);
    let tab = ui.app.active().unwrap();
    assert!(
        archbuilder::running::strip(tab).is_some(),
        "no strip published"
    );
    assert!(said.contains("Place wall"), "{said}");
    assert!(said.contains("New walls"), "{said}");
    // One button for each shape, the single wall among them.
    let shapes = ui
        .frame(Vec::new(), Vec::new())
        .iter()
        .filter(|n| n.role() == egui::accesskit::Role::Button && n.toggled().is_some())
        .count();
    assert!(shapes >= 13, "{shapes} shape buttons: {said}");
}

#[test]
fn a_location_line_chosen_in_the_ribbon_reaches_the_next_wall() {
    let mut ui = wall_tool("running-edit");
    let tab = ui.app.active().unwrap();
    archbuilder::running::change(
        tab,
        archbuilder::running::Change::Location(LocationLine::Exterior.name()),
    );
    ui.frame(Vec::new(), Vec::new());
    ui.frame(Vec::new(), Vec::new());
    let shown = archbuilder::running::read(tab).unwrap();
    assert_eq!(shown.location.as_deref(), Some("exterior"));
    click_model(&mut ui, 0.0, 0.0);
    click_model(&mut ui, 4.0, 0.0);
    let snapshot = ui.snapshot();
    let wall = spatial::objects(&snapshot, archbuilder_model::types::WALL);
    let wall = wall.first().unwrap();
    assert_eq!(
        Wall::from_values(&wall.values).unwrap().location,
        LocationLine::Exterior
    );
    // The tool over, nothing is published and the tab is gone.
    ui.key(egui::Key::Escape);
    ui.key(egui::Key::Escape);
    ui.frame(Vec::new(), Vec::new());
    assert!(archbuilder::running::read(tab).is_none());
    assert!(!texts(&mut ui).contains("Place wall"));
}

#[test]
fn the_palette_of_the_column_tool_gives_the_next_column_its_section() {
    let mut ui = Ui::new("running-column");
    arc_app::shell::platform::install_fonts(ui.ctx());
    ui.menu("archbuilder.column.create");
    ui.frame(Vec::new(), Vec::new());
    let said = texts(&mut ui);
    assert!(said.contains("New columns"), "{said}");
    assert!(said.contains("Section"), "{said}");
    let tab = ui.app.active().unwrap();
    assert!(archbuilder::running::tool(tab).is_some());
    // What the palette asks for reaches the command of the running tool.
    archbuilder::running::change(
        tab,
        archbuilder::running::Change::Param("section", "40x60".into()),
    );
    ui.frame(Vec::new(), Vec::new());
    click_model(&mut ui, 2.0, 2.0);
    let snapshot = ui.snapshot();
    let columns = spatial::objects(&snapshot, archbuilder_model::types::COLUMN);
    assert_eq!(columns.len(), 1);
    let section = archbuilder_model::structural::Column::from_values(&columns[0].values)
        .and_then(|c| spatial::get(&snapshot, c.section))
        .unwrap();
    let name = archbuilder_model::types::text(&section.values, 0).unwrap();
    assert!(name.contains("40"), "{name}");
    ui.menu("archbuilder.railing.create");
    ui.frame(Vec::new(), Vec::new());
    let said = texts(&mut ui);
    assert!(said.contains("Place Railing"), "{said}");
    assert!(said.contains("New railings"), "{said}");
}

#[test]
fn the_type_window_outlives_the_properties_panel_and_applies_layers_in_one_step() {
    use archbuilder_model::element_type::{self as et, Layers, TypeKind};
    let mut ui = Ui::new("running-type-window");
    arc_app::shell::platform::install_fonts(ui.ctx());
    ui.draw_walls();
    let wall = ui.snapshot();
    let wall = spatial::objects(&wall, archbuilder_model::types::WALL)[0].id;
    ui.select(&[wall]);
    ui.choose("Edit type");
    ui.close_panel(archbuilder::PROPERTIES);
    let said = texts(&mut ui);
    assert!(said.contains("apply at once"), "{said}");
    ui.choose("Layers: Edit…");
    let total = |ui: &Ui| {
        let snapshot = ui.snapshot();
        let object = spatial::get(&snapshot, wall).unwrap();
        let (_, kind) = et::type_of_object(&snapshot, &object).unwrap();
        assert!(
            et::of_kind(&snapshot, TypeKind::Wall)
                .iter()
                .any(|t| t.id == kind.id)
        );
        Layers::from_values(&kind.values).unwrap().total()
    };
    let before = total(&ui);
    let shown = format!("{}", (before * 1000.0).round());
    let nodes = ui.frame(Vec::new(), Vec::new());
    let field = nodes
        .iter()
        .find(|n| n.value() == Some(shown.as_str()) && n.bounds().is_some())
        .unwrap_or_else(|| panic!("no thickness {shown}: {}", texts_of(&nodes)));
    let at = common::center(field);
    ui.frame(click_at(at), Vec::new());
    let select_all = egui::Event::Key {
        key: egui::Key::A,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::COMMAND,
    };
    ui.frame(vec![select_all], Vec::new());
    ui.frame(vec![egui::Event::Text("320".into())], Vec::new());
    ui.key(egui::Key::Enter);
    ui.choose("Back to the Type");
    ui.choose("Apply");
    assert!((total(&ui) - 0.32).abs() < 1.0e-9, "{}", total(&ui));
    ui.menu("app.edit.undo");
    assert!((total(&ui) - before).abs() < 1.0e-9, "{}", total(&ui));
}

fn texts_of(nodes: &[egui::accesskit::Node]) -> String {
    nodes
        .iter()
        .filter_map(|n| n.label().or_else(|| n.value()).map(str::to_owned))
        .collect::<Vec<_>>()
        .join(" | ")
}
