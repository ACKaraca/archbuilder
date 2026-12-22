//! What the menus of the Sheets branch ask for runs: several sheets at once, sheet sets and the
//! alignment of viewports.

#![allow(clippy::unwrap_used, clippy::panic, reason = "tests")]

mod common;

use arc_ui::Intent;
use archbuilder::sheet_panel::{aligns_with, new_sheets, set_names, toggle_in_set};
use archbuilder_model::sheet;
use common::Ui;
use serde_json::{Value, json};

fn snapshot(ui: &Ui) -> arc_doc::Snapshot {
    let tab = ui.app.active().unwrap();
    ui.app.tab(tab).unwrap().document().snapshot()
}

fn run(ui: &mut Ui, intent: &Intent) {
    let params: serde_json::Map<String, Value> = intent
        .params
        .iter()
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    ui.invoke(&intent.command, Value::Object(params));
}

#[test]
fn the_sheet_menus_make_sheets_keep_sets_and_align_viewports() {
    let mut ui = Ui::new("sheet-browser");
    ui.draw_walls();
    let intent = new_sheets(&snapshot(&ui), 2);
    run(&mut ui, &intent);
    let sheets = sheet::sheets(&snapshot(&ui));
    assert_eq!(sheets.len(), 2);
    let (first, second) = (sheets[0].id, sheets[1].id);
    for id in [first, second] {
        let intent = toggle_in_set(&snapshot(&ui), "Set 1", id);
        run(&mut ui, &intent);
    }
    assert_eq!(set_names(&snapshot(&ui)), ["Set 1"]);
    assert_eq!(sheet::set_of(&snapshot(&ui), "Set 1").unwrap().1.len(), 2);
    // Taking the last sheet out deletes the set.
    for id in [first, second] {
        let intent = toggle_in_set(&snapshot(&ui), "Set 1", id);
        run(&mut ui, &intent);
    }
    assert!(set_names(&snapshot(&ui)).is_empty());
    let view =
        archbuilder_model::spatial::objects(&snapshot(&ui), archbuilder_model::types::PLAN_VIEW)[0]
            .id;
    ui.invoke(
        "archbuilder.sheet.place_view",
        json!({"sheet": first.to_string(), "view": view.to_string()}),
    );
    let placed = sheet::viewports(&snapshot(&ui), first)[0].object.id;
    // A view stands on one sheet only, so there is nothing to align with yet.
    assert!(aligns_with(&snapshot(&ui), placed).is_empty());
    ui.invoke("archbuilder.storey.add", json!({}));
    let upper =
        archbuilder_model::spatial::objects(&snapshot(&ui), archbuilder_model::types::PLAN_VIEW)
            .into_iter()
            .find(|v| v.id != view)
            .unwrap()
            .id;
    // The walls of the lower storey give the upper plan nothing to draw: copy one up.
    let storey = archbuilder_model::spatial::get(&snapshot(&ui), upper)
        .unwrap()
        .header
        .owner
        .unwrap();
    ui.invoke(
        "archbuilder.wall.create",
        json!({"start": [0.0, 0.0], "end": [4.0, 0.0], "storey": storey.to_string()}),
    );
    ui.invoke(
        "archbuilder.sheet.place_view",
        json!({"sheet": second.to_string(), "view": upper.to_string()}),
    );
    let others = aligns_with(&snapshot(&ui), placed);
    assert_eq!(others.len(), 1, "{others:?}");
    assert!(others[0].1.starts_with("A-102 / 1"), "{others:?}");
    ui.invoke(
        "archbuilder.sheet.align_view",
        json!({"viewport": placed.to_string(), "with": others[0].0.to_string()}),
    );
}
