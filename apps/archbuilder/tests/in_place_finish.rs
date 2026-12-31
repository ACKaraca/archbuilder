//! Finish takes the outline that is still being drawn, and a tab with an unfinished session is
//! not closed without a question.

#![allow(clippy::unwrap_used, reason = "tests")]

mod common;

use arc_app::commands::FILE_CLOSE;
use archbuilder::in_place::{self, Tool};
use archbuilder::shortcuts::ui;
use archbuilder_model::spatial;
use archbuilder_model::types::COMPONENT;
use common::Ui;
use serde_json::json;

#[test]
fn an_unfinished_session_is_asked_about_and_finish_keeps_what_is_drawn() {
    let mut ui = Ui::new("in-place-finish");
    let tab = ui.app.active().unwrap();
    ui.invoke(ui::OPEN_VIEW, json!({"view": "plan"}));
    ui.invoke(ui::IN_PLACE_START, json!({"name": "Bench"}));
    assert!(in_place::active(tab));
    ui.line("extrude");
    ui.line("line");
    in_place::with(tab, |s| {
        if let Tool::Draw(d) = &mut s.tool {
            d.open.points = vec![[10.0, 6.0], [12.0, 6.0], [12.0, 8.0]];
            d.open.bulges = vec![0.0; 3];
        }
    })
    .unwrap();
    ui.menu(FILE_CLOSE);
    assert!(in_place::active(tab), "closed without a question");
    // The button of the session's own tab of the ribbon, above the session window's.
    let top = |ui: &mut Ui, label: &str| {
        let mut nodes = Vec::new();
        for _ in 0..3 {
            nodes = ui.frame(Vec::new(), Vec::new());
        }
        let labels: Vec<_> = nodes.iter().filter_map(|n| n.label()).collect();
        nodes
            .iter()
            .filter(|n| n.label() == Some(label))
            .map(common::center)
            .min_by(|a, b| a.y.total_cmp(&b.y))
            .unwrap_or_else(|| panic!("{label}: {labels:?}"))
    };
    let tab_at = top(&mut ui, "In-Place Element");
    ui.frame(common::click_at(tab_at), Vec::new());
    let finish = top(&mut ui, "Finish");
    assert!(finish.y < 200.0, "not on the ribbon: {finish:?}");
    ui.frame(common::click_at(finish), Vec::new());
    ui.frame(Vec::new(), Vec::new());
    assert!(!in_place::active(tab));
    let made = spatial::objects(&ui.snapshot(), COMPONENT);
    assert_eq!(made.len(), 1);
}
