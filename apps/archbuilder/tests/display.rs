//! The window with the display options of a 3D view: what it shows, what `Cancel` leaves and what
//! `OK` writes.

#![allow(clippy::unwrap_used, clippy::panic, reason = "test code")]

mod common;

use archbuilder_model::model_view::VisualStyle;
use archbuilder_model::view_look::{self, Look};
use archbuilder_model::{spatial, types};
use common::{Ui, center, click_at};
use serde_json::json;

const OPEN: &str = "archbuilder.view.display_options";

/// Clicks what has the label `label`, the last one drawn.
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
}

fn shown(ui: &mut Ui, label: &str) -> bool {
    ui.frame(Vec::new(), Vec::new())
        .iter()
        .any(|n| n.label().or(n.value()) == Some(label))
}

#[test]
fn the_options_are_written_in_one_step_and_cancel_writes_nothing() {
    let mut ui = Ui::new("display-step");
    ui.menu("archbuilder.view.new_3d");
    let view = spatial::objects(&ui.snapshot(), types::MODEL_VIEW)[0].id;
    let stored = |ui: &Ui| view_look::of(&ui.snapshot(), view).unwrap();
    let before = stored(&ui);
    let revision = ui.snapshot().revision();

    ui.menu(OPEN);
    click(&mut ui, "Silhouettes");
    click(&mut ui, "Smooth lines");
    click(&mut ui, "Cancel");
    assert!(!shown(&mut ui, "Silhouettes"), "the window is closed");
    ui.menu(OPEN);
    ui.key(arc_ui::egui::Key::Escape);
    assert!(!shown(&mut ui, "Silhouettes"), "Escape closes it too");
    assert_eq!(ui.snapshot().revision(), revision, "nothing is written");

    ui.menu(OPEN);
    click(&mut ui, "Silhouettes");
    click(&mut ui, "Smooth lines");
    click(&mut ui, "Edges");
    assert_eq!(stored(&ui), before, "the view keeps its display until OK");
    click(&mut ui, "OK");
    // Lit faces without edges are a style of their own.
    let edged = before.0 == VisualStyle::ShadedEdges;
    let set = (
        if edged {
            VisualStyle::Shaded
        } else {
            VisualStyle::ShadedEdges
        },
        Look {
            smooth: false,
            silhouettes: Some(0.7),
            ..Look::default()
        },
    );
    assert_eq!(stored(&ui), set);
    ui.menu("app.edit.undo");
    assert_eq!(stored(&ui), before, "all of it is one undo step");
}

#[test]
fn a_template_that_sets_the_display_locks_the_options() {
    let mut ui = Ui::new("display-locked");
    ui.menu("archbuilder.view.new_3d");
    let view = spatial::objects(&ui.snapshot(), types::MODEL_VIEW)[0]
        .id
        .to_string();
    ui.invoke(
        "archbuilder.view_template.create",
        json!({"name": "T", "view": view}),
    );
    ui.invoke(
        "archbuilder.view_template.apply",
        json!({"views": [view], "template": "T"}),
    );
    let revision = ui.snapshot().revision();
    ui.menu(OPEN);
    assert!(shown(
        &mut ui,
        "The view template sets the display of this view."
    ));
    click(&mut ui, "Silhouettes");
    click(&mut ui, "OK");
    assert_eq!(ui.snapshot().revision(), revision);
}

#[test]
fn shadows_depth_and_light_reach_the_view_before_ok_and_the_file_after() {
    let mut ui = Ui::new("display-light");
    ui.menu("archbuilder.view.new_3d");
    let view = spatial::objects(&ui.snapshot(), types::MODEL_VIEW)[0].id;
    ui.menu(OPEN);
    click(&mut ui, "Cast shadows");
    click(&mut ui, "Darker corners");
    // One group open at a time: the lower ones are scrolled out of the window otherwise.
    click(&mut ui, "Shadows");
    click(&mut ui, "Depth");
    click(&mut ui, "Fade far parts");
    click(&mut ui, "Depth");
    click(&mut ui, "Light");
    click(&mut ui, "Light of sun and sky");
    let stored = |ui: &Ui| view_look::of(&ui.snapshot(), view).unwrap().1;
    assert_eq!(stored(&ui), Look::default(), "nothing is written before OK");
    click(&mut ui, "OK");
    let look = stored(&ui);
    assert!(look.shadows && look.corners && look.sunlight, "{look:?}");
    assert_eq!(look.fade, Some(view_look::Fade::default()));
}

#[test]
fn the_walk_drawn_in_the_plan_plays_and_gives_the_camera_back() {
    let mut ui = Ui::new("walk-play");
    ui.draw_walls();
    ui.invoke("archbuilder.view.open", json!({"view": "plan"}));
    ui.line("archbuilder.view.create_walkthrough");
    for point in ["0,0", "4,0", "4,3"] {
        ui.line(point);
    }
    ui.key(arc_ui::egui::Key::Enter);
    assert_eq!(ui.count(types::MODEL_VIEW), 1, "{}", ui.labels());
    // It moves on by itself, and Escape gives the camera before it back.
    ui.line("play");
    ui.frame(Vec::new(), Vec::new());
    let early = ui.camera().eye();
    std::thread::sleep(std::time::Duration::from_millis(300));
    ui.frame(Vec::new(), Vec::new());
    let later = ui.camera().eye();
    assert!(later.x > early.x + 0.1, "{early:?} {later:?}");
    assert!((later.z - 1.65).abs() < 1e-6, "{later:?}");
    ui.key(arc_ui::egui::Key::Escape);
    ui.frame(Vec::new(), Vec::new());
    ui.frame(Vec::new(), Vec::new());
    assert!(ui.camera().eye().coords.norm() < 1.66, "{:?}", ui.camera());
    ui.line("picture");
    ui.frame(Vec::new(), Vec::new());
    ui.frame(Vec::new(), Vec::new());
    assert!(
        ui.labels().contains("Cameras on the way"),
        "{}",
        ui.labels()
    );
}
