//! Dragging through the window, headless: the pointer events of the viewport, the real picking,
//! in plan, 3D and section views.

#![allow(clippy::unwrap_used, clippy::panic, reason = "tests")]

mod common;

use arc_base::ObjectId;
use arc_ui::egui::{self, PointerButton};
use archbuilder::shortcuts::ui;
use archbuilder_model::spatial;
use archbuilder_model::types::{CEILING, DOOR, FLOOR, WALL};
use common::Ui;
use serde_json::{Value, json};

fn id(v: &Value) -> ObjectId {
    v.as_str().unwrap().parse().unwrap()
}

fn wall(ui: &mut Ui, start: [f64; 2], end: [f64; 2]) -> ObjectId {
    id(&ui.run(
        "archbuilder.wall.create",
        json!({"start": start, "end": end, "height": 3.0}),
    )["wall"])
}

/// A 6 x 4 room.
fn room(ui: &mut Ui) -> [ObjectId; 4] {
    let c = [[0.0, 0.0], [6.0, 0.0], [6.0, 4.0], [0.0, 4.0]];
    [0, 1, 2, 3].map(|k| wall(ui, c[k], c[(k + 1) % 4]))
}

fn only(ui: &Ui, key: &str) -> ObjectId {
    spatial::objects(&ui.snapshot(), key)[0].id
}

/// Where the drawn outline of `id` lies: the mean of its points.
fn middle(ui: &Ui, id: ObjectId) -> [f64; 3] {
    let snapshot = ui.snapshot();
    let points: Vec<[f64; 3]> = archbuilder_model::pick::outline(&snapshot, &[], id)
        .into_iter()
        .flatten()
        .collect();
    let n = f64::from(u32::try_from(points.len()).unwrap());
    [0, 1, 2].map(|k| points.iter().map(|p| p[k]).sum::<f64>() / n)
}

fn moved(before: [f64; 3], after: [f64; 3]) -> bool {
    (0..3).any(|k| (before[k] - after[k]).abs() > 1.0e-6)
}

/// Every label of the window, buttons and menus included, without the cursor's readout.
fn steady(ui: &mut Ui) -> String {
    let nodes = ui.frame(Vec::new(), Vec::new());
    let labels = nodes.iter().filter_map(|n| n.label().or_else(|| n.value()));
    let lines = labels.filter(|l| !l.starts_with("X ")).collect::<Vec<_>>();
    lines.join("\n")
}

/// Opens a saved 3D view looking from `eye` to `target`.
fn look(ui: &mut Ui, eye: [f64; 3], target: [f64; 3]) {
    let view = ui.run(
        "archbuilder.view.create_3d",
        json!({"eye": eye, "target": target}),
    );
    let view = view["view"].as_str().unwrap().to_owned();
    ui.invoke(ui::OPEN_VIEW, json!({"view": view}));
}

fn plan(ui: &mut Ui) {
    ui.invoke(ui::OPEN_VIEW, json!({"view": "plan"}));
    settle(ui);
}

/// Builds the drawing of the open plan, as the window does beside its frames: picking in a plan
/// reads it.
fn settle(ui: &mut Ui) {
    let tab = ui.app.active().unwrap();
    if let Some(view) = archbuilder::plan_state::current(tab) {
        let snapshot = ui.snapshot();
        let view = spatial::get(&snapshot, view).unwrap();
        archbuilder_model::plan::build(
            &snapshot,
            &view,
            &archbuilder_model::plan::Filter::default(),
            &arc_base::Cancel::new(),
        )
        .unwrap();
    }
    ui.frame(Vec::new(), Vec::new());
}

/// Press on `from`, drag to `to`, let go; both points of the model.
fn drag(ui: &mut Ui, from: [f64; 3], to: [f64; 3]) {
    let (from, to) = (ui.screen(from), ui.screen(to));
    ui.drag(from, to);
    ui.drop_at(to);
}

#[test]
fn in_3d_a_selected_ceiling_drags_although_a_wall_lies_behind_it_on_the_view_ray() {
    let mut ui = Ui::new("ceiling3d");
    let walls = room(&mut ui);
    ui.run("archbuilder.ceiling.create", json!({"picks": [[3.0, 2.0]]}));
    look(&mut ui, [3.0, -6.0, 9.0], [3.0, 2.0, 1.0]);
    let ceiling = only(&ui, CEILING);
    ui.select(&[ceiling]);
    let (before, z) = (middle(&ui, ceiling), middle(&ui, ceiling)[2]);
    // Near the far wall: the ray goes on through the ceiling into that wall.
    drag(&mut ui, [3.0, 3.7, z], [2.0, 3.7, z]);
    assert_eq!(ui.selection(), [ceiling]);
    assert!(moved(before, middle(&ui, ceiling)));
    let snapshot = ui.snapshot();
    let far = spatial::get(&snapshot, walls[2]).unwrap();
    let far = archbuilder_model::wall::Wall::from_values(&far.values).unwrap();
    assert_eq!(far.start, [6.0, 4.0]);
}

#[test]
fn in_3d_a_selected_floor_drags_behind_an_unselected_wall_only_where_it_is_seen() {
    let mut ui = Ui::new("floor3d");
    room(&mut ui);
    ui.run("archbuilder.floor.create", json!({"picks": [[3.0, 2.0]]}));
    look(&mut ui, [3.0, -6.0, 9.0], [3.0, 2.0, 0.0]);
    let floor = only(&ui, FLOOR);
    ui.select(&[floor]);
    let before = middle(&ui, floor);
    // On the near wall's face the wall is in front: no move of the floor.
    drag(&mut ui, [3.0, -0.1, 1.5], [2.0, -0.1, 1.5]);
    assert!(!moved(before, middle(&ui, floor)));
    ui.select(&[floor]);
    // Far enough in that the ray passes over the near wall.
    drag(&mut ui, [3.0, 3.5, 0.0], [2.0, 3.5, 0.0]);
    assert!(moved(before, middle(&ui, floor)));
}

#[test]
fn in_3d_a_selected_column_in_front_of_a_door_is_the_one_dragged() {
    let mut ui = Ui::new("column3d");
    let w = wall(&mut ui, [0.0, 0.0], [6.0, 0.0]);
    ui.run(
        "archbuilder.door.place",
        json!({"wall": w.to_string(), "distance": 3.0}),
    );
    ui.run("archbuilder.column.create", json!({"at": [3.0, -1.0]}));
    look(&mut ui, [3.0, -10.0, 5.0], [3.0, 0.0, 1.0]);
    let (door, column) = (only(&ui, DOOR), only(&ui, "archbuilder.column"));
    let (door_at, column_at) = (middle(&ui, door), middle(&ui, column));
    for height in [0.3, 1.0, 1.7] {
        ui.select(&[column]);
        drag(&mut ui, [3.0, -1.0, height], [2.0, -1.0, height]);
        assert_eq!(ui.selection(), [column], "at {height}");
        assert!(moved(column_at, middle(&ui, column)), "at {height}");
        assert!(!moved(door_at, middle(&ui, door)), "at {height}");
        ui.menu(arc_app::commands::EDIT_UNDO);
    }
}

#[test]
fn in_3d_an_unselected_column_in_front_keeps_a_selected_floor_behind_it() {
    let mut ui = Ui::new("hidden3d");
    room(&mut ui);
    ui.run("archbuilder.floor.create", json!({"picks": [[3.0, 2.0]]}));
    ui.run("archbuilder.column.create", json!({"at": [3.0, 2.0]}));
    look(&mut ui, [3.0, -6.0, 9.0], [3.0, 2.0, 0.0]);
    let floor = only(&ui, FLOOR);
    let before = middle(&ui, floor);
    ui.select(&[floor]);
    drag(&mut ui, [3.0, 2.0, 1.5], [2.0, 2.0, 1.5]);
    assert!(!moved(before, middle(&ui, floor)));
}

#[test]
fn in_a_section_a_press_drag_moves_the_selected_wall_and_keeps_the_selection() {
    let mut ui = Ui::new("section");
    let walls = room(&mut ui);
    let view = ui.run(
        "archbuilder.view.create_section",
        json!({"start": [3.0, -2.0], "end": [3.0, 6.0]}),
    );
    let view = view["view"].as_str().unwrap().to_owned();
    ui.invoke(ui::OPEN_VIEW, json!({"view": view}));
    ui.frame(Vec::new(), Vec::new());
    let north = walls[2];
    ui.select(&[north]);
    let before = middle(&ui, north);
    drag(&mut ui, [3.0, 4.0, 1.5], [3.0, 3.0, 1.5]);
    assert_eq!(ui.selection(), [north]);
    let after = middle(&ui, north);
    assert!((after[1] - (before[1] - 1.0)).abs() < 0.05, "{after:?}");
    assert!((after[0] - before[0]).abs() < 1.0e-9);
    // A click still selects what the drawing has there.
    let south = ui.screen([3.0, 0.0, 1.5]);
    ui.button(south, PointerButton::Primary, true);
    ui.drop_at(south);
    assert_eq!(ui.selection(), [walls[0]]);
}

#[test]
fn a_right_click_that_cancels_a_drag_does_not_swallow_the_next_context_menu() {
    let mut ui = Ui::new("menu");
    let w = wall(&mut ui, [0.0, 0.0], [6.0, 0.0]);
    plan(&mut ui);
    ui.select(&[w]);
    let before = steady(&mut ui);
    let (from, to) = (ui.screen([3.0, 0.0, 0.0]), ui.screen([3.0, 1.0, 0.0]));
    ui.drag(from, to);
    ui.button(to, PointerButton::Secondary, true);
    ui.button(to, PointerButton::Secondary, false);
    ui.drop_at(to);
    assert_eq!(steady(&mut ui), before);
    ui.button(from, PointerButton::Secondary, true);
    ui.button(from, PointerButton::Secondary, false);
    assert_ne!(steady(&mut ui), before, "no menu");
}

#[test]
fn a_drag_whose_release_is_lost_is_not_committed_by_a_later_click() {
    for focus_lost in [false, true] {
        let mut ui = Ui::new(if focus_lost { "lost-focus" } else { "lost" });
        let w = wall(&mut ui, [0.0, 0.0], [6.0, 0.0]);
        plan(&mut ui);
        ui.select(&[w]);
        let before = middle(&ui, w);
        let (from, to) = (ui.screen([3.0, 0.0, 0.0]), ui.screen([3.0, 1.0, 0.0]));
        ui.drag(from, to);
        if focus_lost {
            // Back in the window, the button that was let go elsewhere is seen at last.
            ui.focus(false);
            ui.focus(true);
            ui.drop_at(to);
        } else {
            let elsewhere = ui.screen([3.0, 2.0, 0.0]);
            ui.point(elsewhere);
            ui.button(elsewhere, PointerButton::Primary, true);
            ui.drop_at(elsewhere);
        }
        assert!(!moved(before, middle(&ui, w)), "focus lost: {focus_lost}");
    }
}

#[test]
fn a27_a_drag_at_the_edge_pans_without_zooming_at_scale_two() {
    let mut ui = Ui::new("edge");
    let w = wall(&mut ui, [0.0, 0.0], [6.0, 0.0]);
    ui.ctx().set_pixels_per_point(2.0);
    plan(&mut ui);
    ui.select(&[w]);
    let from = ui.screen([3.0, 0.0, 0.0]);
    let canvas = ui
        .frame(Vec::new(), Vec::new())
        .iter()
        .find(|n| n.role() == egui::accesskit::Role::Canvas)
        .and_then(egui::accesskit::Node::bounds)
        .unwrap();
    #[allow(clippy::cast_possible_truncation, reason = "a pixel position")]
    let edge = egui::pos2(canvas.x1 as f32 - 5.0, from.y);
    ui.drag(from, edge);
    let height = |ui: &mut Ui| {
        let a = ui.screen([0.0, 0.0, 0.0]);
        let b = ui.screen([1.0, 0.0, 0.0]);
        b.x - a.x
    };
    let start = height(&mut ui);
    for _ in 0..60 {
        ui.frame(Vec::new(), Vec::new());
    }
    let end = height(&mut ui);
    assert!((end - start).abs() < 0.005 * start, "{start} {end}");
}

#[test]
fn undo_during_a_drag_cancels_the_drag_and_nothing_else() {
    let mut ui = Ui::new("undo");
    let w = wall(&mut ui, [0.0, 0.0], [6.0, 0.0]);
    plan(&mut ui);
    ui.select(&[w]);
    let before = middle(&ui, w);
    let (from, to) = (ui.screen([3.0, 0.0, 0.0]), ui.screen([3.0, 1.0, 0.0]));
    ui.drag(from, to);
    ui.menu(arc_app::commands::EDIT_UNDO);
    assert_eq!(spatial::objects(&ui.snapshot(), WALL).len(), 1);
    ui.drop_at(to);
    assert!(!moved(before, middle(&ui, w)));
}

#[test]
fn a13_a18_in_plan_a_column_moves_when_selected_and_a_box_starts_on_it_when_not() {
    let mut ui = Ui::new("column-plan");
    ui.run("archbuilder.column.create", json!({"at": [2.0, 2.0]}));
    wall(&mut ui, [0.0, 0.0], [6.0, 0.0]);
    plan(&mut ui);
    let column = only(&ui, "archbuilder.column");
    let before = middle(&ui, column);
    drag(&mut ui, [2.0, 2.0, 0.0], [3.0, 2.0, 0.0]);
    assert!(!moved(before, middle(&ui, column)), "not selected: a box");
    settle(&mut ui);
    ui.select(&[column]);
    drag(&mut ui, [2.0, 2.0, 0.0], [3.0, 2.0, 0.0]);
    assert!((middle(&ui, column)[0] - before[0] - 1.0).abs() < 0.05);
    assert_eq!(ui.selection(), [column]);
}

#[test]
fn escape_during_a_drag_ends_the_drag_and_keeps_the_selection() {
    let mut ui = Ui::new("escape-drag");
    let w = wall(&mut ui, [0.0, 0.0], [6.0, 0.0]);
    plan(&mut ui);
    ui.select(&[w]);
    let before = middle(&ui, w);
    let (from, to) = (ui.screen([3.0, 0.0, 0.0]), ui.screen([3.0, 1.0, 0.0]));
    ui.drag(from, to);
    ui.key(egui::Key::Escape);
    ui.drop_at(to);
    assert_eq!(ui.selection(), [w]);
    assert!(!moved(before, middle(&ui, w)));
}

#[test]
fn in_plan_escape_during_a_box_ends_the_box_and_keeps_the_selection() {
    let mut ui = Ui::new("escape");
    let w = wall(&mut ui, [0.0, 0.0], [6.0, 0.0]);
    plan(&mut ui);
    ui.select(&[w]);
    let (from, to) = (ui.screen([1.0, 2.0, 0.0]), ui.screen([4.0, 1.0, 0.0]));
    ui.drag(from, to);
    ui.key(egui::Key::Escape);
    ui.drop_at(to);
    assert_eq!(ui.selection(), [w]);
    // The next one clears it.
    ui.key(egui::Key::Escape);
    assert!(ui.selection().is_empty());
}

#[test]
fn a_drag_is_judged_when_the_pointer_rests() {
    let mut ui = Ui::new("rest");
    let walls = room(&mut ui);
    ui.run(
        "archbuilder.door.place",
        json!({"wall": walls[0].to_string(), "distance": 4.5}),
    );
    plan(&mut ui);
    ui.select(&walls[1..2]);
    let (from, to) = (ui.screen([6.0, 2.0, 0.0]), ui.screen([3.0, 2.0, 0.0]));
    ui.drag(from, to);
    // The last move is taken on the frame after it.
    ui.frame(Vec::new(), Vec::new());
    assert_ne!(
        ui.cursor,
        egui::CursorIcon::NotAllowed,
        "not asked while moving"
    );
    std::thread::sleep(std::time::Duration::from_millis(200));
    ui.frame(Vec::new(), Vec::new());
    assert_eq!(
        ui.cursor,
        egui::CursorIcon::NotAllowed,
        "the door would be cut"
    );
}

#[test]
fn moves_of_one_frame_are_previewed_once_and_the_release_takes_the_last() {
    let mut ui = Ui::new("coalesce");
    let w = wall(&mut ui, [0.0, 0.0], [6.0, 0.0]);
    plan(&mut ui);
    ui.select(&[w]);
    let before = middle(&ui, w);
    let (from, to) = (ui.screen([3.0, 0.0, 0.0]), ui.screen([3.0, 1.0, 0.0]));
    ui.point(from);
    ui.button(from, PointerButton::Primary, true);
    ui.point(from.lerp(to, 0.5));
    let moves = [0.6, 0.8, 1.0].map(|t| egui::Event::PointerMoved(from.lerp(to, t)));
    let mut events = moves.to_vec();
    events.push(egui::Event::PointerButton {
        pos: to,
        button: PointerButton::Primary,
        pressed: false,
        modifiers: egui::Modifiers::NONE,
    });
    ui.frame(events, Vec::new());
    ui.frame(Vec::new(), Vec::new());
    assert!((middle(&ui, w)[1] - before[1] - 1.0).abs() < 0.05);
}
