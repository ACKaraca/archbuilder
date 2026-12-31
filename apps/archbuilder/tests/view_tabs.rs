//! The open views as tabs, the sheet in the drawing area and the bar under the viewport.

#![allow(clippy::unwrap_used, clippy::panic, reason = "tests")]

mod common;

use archbuilder::view_tabs::{self, Item};
use archbuilder_model::{spatial, types, view_look};
use common::{Ui, center, click_at};
use serde_json::json;

/// Clicks the button with the label `label`.
fn click(ui: &mut Ui, label: &str) {
    let nodes = ui.frame(Vec::new(), Vec::new());
    let at = nodes
        .iter()
        .rev()
        .find(|n| n.label() == Some(label) && n.bounds().is_some())
        .map(center)
        .unwrap_or_else(|| panic!("{label} is not shown"));
    ui.frame(click_at(at), Vec::new());
    ui.frame(Vec::new(), Vec::new());
    ui.frame(Vec::new(), Vec::new());
}

fn open(ui: &Ui) -> (Vec<Item>, Item) {
    view_tabs::list(ui.app.active().unwrap())
}

#[test]
fn views_stay_open_and_a_closed_or_deleted_one_gives_way_to_its_neighbor() {
    let mut ui = Ui::new("view-tabs");
    ui.draw_walls();
    let plan = spatial::objects(&ui.snapshot(), types::PLAN_VIEW)[0].id;
    ui.invoke("archbuilder.view.open", json!({"view": plan.to_string()}));
    ui.menu("archbuilder.view.new_3d");
    let saved = spatial::objects(&ui.snapshot(), types::MODEL_VIEW)[0].id;
    let [a, b, c] = [None, Some(plan), Some(saved)].map(Item::View);
    assert_eq!(open(&ui), (vec![a, b, c], c));

    ui.invoke("archbuilder.view.open", json!({"view": plan.to_string()}));
    assert_eq!(open(&ui), (vec![a, b, c], b), "no second tab");

    let name = view_tabs::face(&ui.snapshot(), &ui.localizer, b).0;
    click(&mut ui, &format!("Close view {name}"));
    assert_eq!(open(&ui), (vec![a, c], c));

    ui.invoke(
        "archbuilder.view.delete",
        json!({"view": saved.to_string()}),
    );
    ui.frame(Vec::new(), Vec::new());
    assert_eq!(open(&ui), (vec![a], a));
}

#[test]
fn a_sheet_goes_into_the_drawing_area_and_back_into_its_window() {
    let mut ui = Ui::new("view-tabs-sheet");
    ui.invoke("archbuilder.sheet.create", json!({"number": "A-101"}));
    let sheet = archbuilder_model::sheet::sheets(&ui.snapshot())[0].id;
    ui.frame(Vec::new(), Vec::new());
    click(&mut ui, "Open in the drawing area");
    assert_eq!(open(&ui).1, Item::Sheet(sheet));
    click(&mut ui, "Show in a window");
    ui.frame(Vec::new(), Vec::new());
    assert_eq!(open(&ui), (vec![Item::View(None)], Item::View(None)));
    click(&mut ui, "Open in the drawing area");
    assert_eq!(open(&ui).1, Item::Sheet(sheet));
}

#[test]
fn the_bar_switches_what_the_open_view_shows() {
    let mut ui = Ui::new("view-bar");
    ui.draw_walls();
    ui.menu("archbuilder.view.new_3d");
    let view = spatial::objects(&ui.snapshot(), types::MODEL_VIEW)[0].id;
    let look = |ui: &Ui| view_look::of(&ui.snapshot(), view).unwrap().1;
    let before = look(&ui);
    click(&mut ui, "Shadows of this view");
    assert_eq!(look(&ui).shadows, !before.shadows);
    ui.menu("app.edit.undo");
    assert_eq!(look(&ui), before, "one undo step");

    let plan = spatial::objects(&ui.snapshot(), types::PLAN_VIEW)[0].id;
    ui.invoke("archbuilder.view.open", json!({"view": plan.to_string()}));
    let underlay = |ui: &Ui| {
        archbuilder_model::view::settings_of(
            &ui.snapshot(),
            &spatial::get(&ui.snapshot(), plan).unwrap(),
        )
        .unwrap()
        .underlay
    };
    // As the plan range window leaves it: a stored base level, which wins over the flag.
    ui.invoke(
        "archbuilder.view.set_setting",
        json!({"view": plan.to_string(), "key": "underlay.base", "value": "none"}),
    );
    let before = underlay(&ui);
    click(&mut ui, "Show the storey below");
    assert_eq!(underlay(&ui), !before);
}
