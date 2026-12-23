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
fn a_refused_move_is_shown_without_resting() {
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

/// The values of an object, to see whether it moved.
fn values(ui: &Ui, id: ObjectId) -> String {
    format!("{:?}", spatial::get(&ui.snapshot(), id).unwrap().values)
}

#[test]
#[allow(clippy::too_many_lines, reason = "one row per kind")]
fn every_selected_kind_the_move_command_accepts_is_dragged_in_the_plan() {
    let square = json!([[0.0, 0.0], [4.0, 0.0], [4.0, 3.0], [0.0, 3.0]]);
    let line = json!([[0.0, 0.0], [4.0, 0.0]]);
    let ends = |extra: Value| {
        let mut params = json!({"start": [0.0, 0.0], "end": [4.0, 0.0]});
        params
            .as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        params
    };
    // The command, its parameters, the kind made and where it is taken hold of.
    let table = [
        (
            "wall.create",
            ends(json!({"height": 3.0})),
            "wall",
            [2.0, 0.0],
        ),
        ("grid.create", ends(json!({})), "grid", [2.0, 0.0]),
        (
            "reference_plane.create",
            ends(json!({})),
            "reference_plane",
            [2.0, 0.0],
        ),
        (
            "separation.create",
            json!({"points": line, "closed": false}),
            "separation",
            [2.0, 0.0],
        ),
        (
            "floor.create",
            json!({"points": square}),
            "floor",
            [2.0, 1.5],
        ),
        ("roof.create", json!({"points": square}), "roof", [2.0, 0.0]),
        ("roof.create", json!({"points": square}), "roof", [1.4, 0.3]),
        (
            "ceiling.create",
            json!({"points": square}),
            "ceiling",
            [1.4, 0.3],
        ),
        (
            "column.create",
            json!({"at": [2.0, 1.0]}),
            "column",
            [2.0, 1.0],
        ),
        ("beam.create", ends(json!({})), "beam", [2.0, 0.0]),
        (
            "shaft.create",
            json!({"points": square}),
            "shaft",
            [2.0, 0.0],
        ),
        (
            "pad.create",
            json!({"points": square, "elevation": 0.0}),
            "pad",
            [2.0, 0.0],
        ),
        (
            "property_line.create",
            json!({"points": square}),
            "property_line",
            [2.0, 0.0],
        ),
        ("mass.create", json!({"points": square}), "mass", [2.0, 0.0]),
        ("stair.create", ends(json!({})), "stair", [1.0, 0.0]),
        (
            "ramp.create",
            json!({"start": [0.0, 0.0], "to": [4.0, 0.0]}),
            "ramp",
            [2.0, 0.0],
        ),
        (
            "railing.create",
            json!({"points": line}),
            "railing",
            [2.0, 0.0],
        ),
    ];
    let mut failed = Vec::new();
    for (command, mut params, kind, grab) in table {
        if command == "stair.create" {
            params = json!({"start": [0.0, 0.0], "to": [4.0, 0.0]});
        }
        let mut ui = Ui::new(&format!("kind-{kind}-{}-{}", grab[0], grab[1]));
        ui.run(&format!("archbuilder.{command}"), params);
        plan(&mut ui);
        let element = only(&ui, &format!("archbuilder.{kind}"));
        ui.select(&[element]);
        let before = values(&ui, element);
        drag(
            &mut ui,
            [grab[0], grab[1], 0.0],
            [grab[0], grab[1] + 1.0, 0.0],
        );
        if ui.selection() != [element] || values(&ui, element) == before {
            failed.push(format!("{kind}: not moved"));
            continue;
        }
        ui.menu(arc_app::commands::EDIT_UNDO);
        if values(&ui, element) != before {
            failed.push(format!("{kind}: not one undo step"));
        }
    }
    assert!(failed.is_empty(), "{failed:?}");
}

#[test]
fn a_slab_edge_in_the_selection_does_not_block_the_move_of_the_rest() {
    let mut ui = Ui::new("slab-edge");
    let walls = room(&mut ui);
    ui.run("archbuilder.floor.create", json!({"picks": [[3.0, 2.0]]}));
    let floor = only(&ui, FLOOR);
    ui.run(
        "archbuilder.floor_edge.create",
        json!({"floor": floor.to_string(), "edges": [0]}),
    );
    plan(&mut ui);
    let edge = only(&ui, "archbuilder.floor_edge");
    let mut all = walls.to_vec();
    all.extend([floor, edge]);
    ui.select(&all);
    let before = middle(&ui, walls[0]);
    drag(&mut ui, [3.0, 0.0, 0.0], [3.0, 1.0, 0.0]);
    assert_eq!(ui.selection(), all);
    assert!(moved(before, middle(&ui, walls[0])));
}

#[test]
fn arrow_keys_leave_a_room_alone_without_its_walls() {
    let mut ui = Ui::new("room-nudge");
    room(&mut ui);
    ui.run("archbuilder.room.place", json!({"points": [[3.0, 2.0]]}));
    plan(&mut ui);
    let placed = only(&ui, "archbuilder.room");
    ui.select(&[placed]);
    let before = values(&ui, placed);
    ui.key(egui::Key::ArrowRight);
    assert_eq!(values(&ui, placed), before);
}

#[test]
fn in_a_section_a_selected_grid_line_is_dragged() {
    let mut ui = Ui::new("section-grid");
    room(&mut ui);
    ui.run(
        "archbuilder.grid.create",
        json!({"start": [0.0, 2.0], "end": [6.0, 2.0]}),
    );
    let view = ui.run(
        "archbuilder.view.create_section",
        json!({"start": [3.0, -2.0], "end": [3.0, 6.0]}),
    );
    let view = view["view"].as_str().unwrap().to_owned();
    ui.invoke(ui::OPEN_VIEW, json!({"view": view}));
    ui.frame(Vec::new(), Vec::new());
    let grid = only(&ui, "archbuilder.grid");
    ui.select(&[grid]);
    let before = values(&ui, grid);
    drag(&mut ui, [3.0, 2.0, 1.5], [3.0, 3.0, 1.5]);
    assert_eq!(ui.selection(), [grid]);
    assert_ne!(values(&ui, grid), before);
}

/// Walls far out, so that a drag stays clear of the edge of the view, where the view pans.
fn far_out(ui: &mut Ui) {
    for y in [-4.0, 8.0] {
        wall(ui, [-4.0, y], [10.0, y]);
    }
}

/// Places a wall from (2, 3) down with the wall tool, clicking at `at`; returns it.
fn draw_down_to(ui: &mut Ui, at: [f64; 2]) -> archbuilder_model::wall::Wall {
    let before: Vec<ObjectId> = spatial::objects(&ui.snapshot(), WALL)
        .iter()
        .map(|o| o.id)
        .collect();
    ui.line("wall");
    ui.line("2,3");
    let at = ui.screen([at[0], at[1], 0.0]);
    ui.point(at);
    ui.button(at, PointerButton::Primary, true);
    ui.drop_at(at);
    ui.key(egui::Key::Escape);
    ui.key(egui::Key::Escape);
    let snapshot = ui.snapshot();
    let new = spatial::objects(&snapshot, WALL)
        .into_iter()
        .find(|o| !before.contains(&o.id))
        .unwrap();
    archbuilder_model::wall::Wall::from_values(&new.values).unwrap()
}

#[test]
fn a15_a_wall_drawn_onto_a_face_of_a_drawn_plan_lands_on_the_baseline() {
    let mut ui = Ui::new("a15-drawn");
    room(&mut ui);
    plan(&mut ui);
    let new = draw_down_to(&mut ui, [2.0, 0.11]);
    assert_eq!(new.end, [2.0, 0.0]);
}

/// Where the column's plan box is centered.
fn column_at(ui: &Ui) -> [f64; 3] {
    middle(ui, only(ui, "archbuilder.column"))
}

#[test]
fn a_column_corner_lands_on_the_inner_corner_the_joins_leave() {
    let mut ui = Ui::new("inner-corner");
    room(&mut ui);
    far_out(&mut ui);
    ui.run(
        "archbuilder.column.create",
        json!({"at": [3.0, 2.0], "section": "40x40"}),
    );
    plan(&mut ui);
    let column = only(&ui, "archbuilder.column");
    ui.select(&[column]);
    let before = column_at(&ui);
    // Taken by its lower right corner and brought a little past the inner corner (5.9, 0.1).
    drag(&mut ui, [3.2, 1.8, 0.0], [5.93, 0.13, 0.0]);
    let after = column_at(&ui);
    let by = [after[0] - before[0], after[1] - before[1]];
    assert!(
        (by[0] - 2.7).abs() < 1.0e-9 && (by[1] + 1.7).abs() < 1.0e-9,
        "{by:?}"
    );
}

#[test]
fn a_column_of_an_odd_size_moves_by_whole_steps() {
    let mut ui = Ui::new("odd-column");
    far_out(&mut ui);
    ui.run(
        "archbuilder.column.create",
        json!({"at": [2.0, 1.0], "section": "25x25"}),
    );
    plan(&mut ui);
    let column = only(&ui, "archbuilder.column");
    ui.select(&[column]);
    let before = column_at(&ui);
    // By a corner, which lies between two grid lines.
    drag(&mut ui, [2.125, 1.125, 0.0], [3.125, 1.125, 0.0]);
    let after = column_at(&ui);
    assert!((after[0] - before[0] - 1.0).abs() < 1.0e-9, "{after:?}");
}

#[test]
fn a_hidden_wall_attracts_nothing() {
    let mut ui = Ui::new("hidden-target");
    let walls = room(&mut ui);
    plan(&mut ui);
    ui.select(&walls[0..1]);
    ui.invoke(ui::HIDE, json!({}));
    settle(&mut ui);
    let new = draw_down_to(&mut ui, [2.0, 0.11]);
    assert!((new.end[1] - 0.11).abs() < 0.02, "{:?}", new.end);
}

#[test]
fn f4_steps_the_snap_while_the_command_line_has_the_focus() {
    let mut ui = Ui::new("f4");
    room(&mut ui);
    plan(&mut ui);
    ui.line("wall");
    ui.line("2,3");
    let at = ui.screen([2.0, 0.11, 0.0]);
    ui.point(at);
    ui.key(egui::Key::F4);
    ui.button(at, PointerButton::Primary, true);
    ui.drop_at(at);
    ui.key(egui::Key::Escape);
    let snapshot = ui.snapshot();
    let ends: Vec<[f64; 2]> = spatial::objects(&snapshot, WALL)
        .iter()
        .filter_map(|o| archbuilder_model::wall::Wall::from_values(&o.values))
        .filter(|w| w.start == [2.0, 3.0])
        .map(|w| w.end)
        .collect();
    assert_eq!(ends.len(), 1);
    assert_ne!(ends[0], [2.0, 0.0], "the next candidate");
}

#[test]
fn the_snap_names_the_wall_the_point_is_on() {
    let mut ui = Ui::new("wall-name");
    wall(&mut ui, [0.0, 0.0], [6.0, 0.0]);
    let stem = wall(&mut ui, [1.0, 0.0], [1.0, 3.0]);
    let snapshot = ui.snapshot();
    let name = archbuilder_model::types::text(
        &spatial::get(&snapshot, stem).unwrap().values,
        archbuilder_model::types::wall::NAME,
    )
    .map(str::to_owned);
    // On the axis of the second wall, within a thickness of the first.
    let found = archbuilder::snap::wall_named(&snapshot, [1.0, 0.17], None);
    assert_eq!(found, name);
}

#[test]
fn edges_of_columns_and_floors_are_targets() {
    let mut ui = Ui::new("edges");
    ui.run(
        "archbuilder.floor.create",
        json!({"points": [[0.0, 0.0], [4.0, 0.0], [4.0, 3.0], [0.0, 3.0]]}),
    );
    ui.run(
        "archbuilder.column.create",
        json!({"at": [8.0, 1.0], "section": "40x40"}),
    );
    let snapshot = ui.snapshot();
    let storey = only(&ui, "archbuilder.storey");
    let scene = archbuilder::snap::Scene::of_storey(&snapshot, storey, &[], [0.0; 2], Some(100.0));
    let at = |pointer: [f64; 2]| {
        let mut input = scene.input(pointer, Some(100.0), None);
        input.axis_end = false;
        let hit = archbuilder::snap::snap(&input).unwrap();
        (hit.point, hit.kind)
    };
    use archbuilder::snap::Kind;
    assert_eq!(at([4.03, 3.03]), ([4.0, 3.0], Kind::Corner), "floor corner");
    assert_eq!(at([2.02, 0.03]), ([2.0, 0.0], Kind::Midpoint), "floor edge");
    assert_eq!(at([1.2, 0.04]), ([1.2, 0.0], Kind::Nearest));
    assert_eq!(
        at([8.21, 1.09]),
        ([8.2, 1.09], Kind::Nearest),
        "column edge"
    );
    assert_eq!(at([8.01, 0.81]), ([8.0, 0.8], Kind::Midpoint));
}

#[test]
fn a_joined_wall_dragged_along_itself_is_not_a_step() {
    let mut ui = Ui::new("along");
    let walls = room(&mut ui);
    plan(&mut ui);
    ui.select(&walls[0..1]);
    let before = ui.snapshot().revision();
    drag(&mut ui, [3.0, 0.0, 0.0], [4.0, 0.0, 0.0]);
    assert_eq!(ui.snapshot().revision(), before);
}

/// The drawing's rectangle in the window.
fn canvas(ui: &mut Ui) -> egui::Rect {
    let nodes = ui.frame(Vec::new(), Vec::new());
    let b = nodes
        .iter()
        .find(|n| n.role() == egui::accesskit::Role::Canvas)
        .and_then(egui::accesskit::Node::bounds)
        .unwrap();
    #[allow(clippy::cast_possible_truncation, reason = "window pixels")]
    let p = |x: f64, y: f64| egui::pos2(x as f32, y as f32);
    egui::Rect::from_min_max(p(b.x0, b.y0), p(b.x1, b.y1))
}

#[test]
fn a33_undo_of_a_move_out_of_view_is_named_and_the_arrow_frames_it() {
    let mut ui = Ui::new("a33");
    let walls = room(&mut ui);
    plan(&mut ui);
    ui.select(&walls[0..1]);
    drag(&mut ui, [3.0, 0.0, 0.0], [3.0, -0.5, 0.0]);
    let text = steady(&mut ui).replace(['\u{2068}', '\u{2069}'], "");
    let words = "Moved Wall 1 by 0.5 m · 2 walls follow";
    assert!(text.contains(words), "{text}");
    ui.key(egui::Key::Escape);
    // Pan the room out of the view to the left.
    let view = canvas(&mut ui);
    let from = view.center();
    let to = from - egui::vec2(view.width() * 1.2, 0.0);
    ui.point(from);
    ui.button(from, PointerButton::Middle, true);
    ui.point(from.lerp(to, 0.5));
    ui.point(to);
    ui.button(to, PointerButton::Middle, false);
    let changed = [walls[0], walls[1], walls[3]];
    let shown = |ui: &mut Ui| {
        let view = canvas(ui);
        changed.map(|w| {
            let at = ui.screen(middle(ui, w));
            (view.contains(at), at - view.center())
        })
    };
    assert!(shown(&mut ui).iter().all(|(seen, _)| !seen));
    ui.menu(arc_app::commands::EDIT_UNDO);
    ui.frame(Vec::new(), Vec::new());
    let text = steady(&mut ui).replace(['\u{2068}', '\u{2069}'], "");
    assert!(text.contains(&format!("Undone: {words}")), "{text}");
    // The arrow stands on the edge towards the changes; a click on it brings them back.
    let view = canvas(&mut ui);
    let sum = shown(&mut ui)
        .iter()
        .fold(egui::Vec2::ZERO, |sum, (_, v)| sum + *v);
    let half = view.size() / 2.0 - egui::vec2(28.0, 28.0);
    let t = (half.x / sum.x.abs()).min(half.y / sum.y.abs());
    let arrow = view.center() + sum * t;
    let selected = ui.selection();
    ui.point(arrow);
    ui.button(arrow, PointerButton::Primary, true);
    ui.drop_at(arrow);
    ui.frame(Vec::new(), Vec::new());
    assert!(shown(&mut ui).iter().all(|(seen, _)| *seen));
    assert_eq!(ui.selection(), selected);
}

#[test]
fn corners_and_edges_of_roofs_are_targets() {
    let mut ui = Ui::new("roof-edges");
    ui.run(
        "archbuilder.roof.create",
        json!({"points": [[0.0, 0.0], [4.0, 0.0], [4.0, 3.0], [0.0, 3.0]]}),
    );
    let snapshot = ui.snapshot();
    let storey = only(&ui, "archbuilder.storey");
    let scene = archbuilder::snap::Scene::of_storey(&snapshot, storey, &[], [0.0; 2], Some(100.0));
    let at = |pointer: [f64; 2]| {
        let mut input = scene.input(pointer, Some(100.0), None);
        input.axis_end = false;
        let hit = archbuilder::snap::snap(&input).unwrap();
        (hit.point, hit.kind)
    };
    use archbuilder::snap::Kind;
    // The outline as drawn, 0.5 m out from the footprint by the overhang.
    assert_eq!(at([4.53, 3.53]), ([4.5, 3.5], Kind::Corner), "roof corner");
    let (on, kind) = at([1.2, -0.46]);
    assert!((on[0] - 1.2).abs() < 1.0e-9 && on[1] == -0.5, "{on:?}");
    assert_eq!(kind, Kind::Nearest, "roof edge");
}

#[test]
fn a_wall_end_is_a_target_while_the_plan_is_drawn_anew() {
    let mut ui = Ui::new("rebuilding");
    wall(&mut ui, [0.0, 0.0], [5.0, 0.0]);
    far_out(&mut ui);
    plan(&mut ui);
    // An edit, and no time for the new drawing.
    wall(&mut ui, [8.0, 0.0], [8.0, 1.0]);
    let new = draw_down_to(&mut ui, [4.98, 0.02]);
    assert_eq!(new.end, [5.0, 0.0]);
}

#[test]
fn a5_an_end_dragged_past_the_reach_of_a_15_degree_ray_goes_where_the_pointer_is() {
    let mut ui = Ui::new("a5-reach");
    let w = wall(&mut ui, [0.0, 0.0], [5.0, 0.0]);
    far_out(&mut ui);
    plan(&mut ui);
    ui.select(&[w]);
    drag(&mut ui, [5.0, 0.0, 0.0], [5.0, 1.0, 0.0]);
    let snapshot = ui.snapshot();
    let object = spatial::get(&snapshot, w).unwrap();
    let after = archbuilder_model::wall::Wall::from_values(&object.values).unwrap();
    // Within a pointer's pixel of (5, 1), not on the ray at (4.92, 1.32).
    assert!(
        (after.end[0] - 5.0).abs() < 0.02 && (after.end[1] - 1.0).abs() < 0.02,
        "{:?}",
        after.end
    );
}

/// Zooms the plan about `at` until a meter is near `per_meter` pixels wide.
fn zoom(ui: &mut Ui, at: [f64; 2], per_meter: f32) {
    for _ in 0..200 {
        let a = ui.screen([at[0], at[1], 0.0]);
        let width = ui.screen([at[0] + 1.0, at[1], 0.0]).x - a.x;
        let off = (per_meter / width).ln();
        if off.abs() < 0.04 {
            return;
        }
        ui.point(a);
        let delta = egui::vec2(0.0, (off * 60.0).clamp(-30.0, 30.0));
        ui.frame(
            vec![egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                source: egui::MouseWheelSource::Wheel,
                delta,
                phase: egui::TouchPhase::Move,
                modifiers: egui::Modifiers::NONE,
            }],
            Vec::new(),
        );
    }
    panic!("no zoom near {per_meter} px/m");
}

#[test]
fn a_move_by_a_meter_is_a_meter_at_every_zoom() {
    for (k, per_meter) in [45.0, 60.0, 100.0, 150.0].into_iter().enumerate() {
        let mut ui = Ui::new(&format!("meter-{k}"));
        let w = wall(&mut ui, [1.0, 0.0], [3.0, 0.0]);
        for (at, section) in [([0.0, 1.0], "35x35"), ([0.0, 2.0], "25x25")] {
            ui.run(
                "archbuilder.column.create",
                json!({"at": at, "section": section}),
            );
        }
        plan(&mut ui);
        zoom(&mut ui, [2.0, 0.5], per_meter);
        settle(&mut ui);
        ui.select(&[w]);
        let before = middle(&ui, w);
        drag(&mut ui, [2.0, 0.0, 0.0], [3.0, 0.0, 0.0]);
        let by = middle(&ui, w)[0] - before[0];
        assert!((by - 1.0).abs() < 1.0e-9, "wall at {per_meter}: {by}");
        for column in spatial::objects(&ui.snapshot(), "archbuilder.column") {
            ui.key(egui::Key::Escape);
            settle(&mut ui);
            ui.select(&[column.id]);
            let before = middle(&ui, column.id);
            let [x, y] = [before[0], before[1]];
            drag(&mut ui, [x, y, 0.0], [x + 1.0, y, 0.0]);
            let by = middle(&ui, column.id)[0] - before[0];
            assert!((by - 1.0).abs() < 1.0e-9, "column at {per_meter}: {by}");
        }
    }
}

#[test]
fn selected_area_and_run_elements_are_dragged_in_3d_and_in_a_section() {
    let square = json!([[0.0, 0.0], [4.0, 0.0], [4.0, 3.0], [0.0, 3.0]]);
    let line = json!([[0.0, 0.0], [4.0, 0.0]]);
    // The command, its parameters, the kind, where it is taken hold of in 3D and, for the
    // section along x = 2, the point across and above the drawn line.
    let table = [
        (
            "roof.create",
            json!({"points": square}),
            "roof",
            [1.4, 0.3],
            Some(1.5),
        ),
        (
            "ceiling.create",
            json!({"points": square}),
            "ceiling",
            [1.4, 0.3],
            Some(1.5),
        ),
        (
            "floor.create",
            json!({"points": square}),
            "floor",
            [1.4, 0.3],
            Some(1.5),
        ),
        (
            "stair.create",
            json!({"start": [0.0, 0.0], "to": [4.0, 0.0]}),
            "stair",
            [1.0, 0.0],
            Some(0.0),
        ),
        (
            "ramp.create",
            json!({"start": [0.0, 0.0], "to": [4.0, 0.0], "rise": 1.0}),
            "ramp",
            [2.0, 0.0],
            Some(0.0),
        ),
        (
            "railing.create",
            json!({"points": line}),
            "railing",
            [2.0, 0.0],
            Some(0.0),
        ),
        (
            "separation.create",
            json!({"points": line, "closed": false}),
            "separation",
            [2.0, 0.0],
            None,
        ),
    ];
    let mut failed = Vec::new();
    for (command, params, kind, grab, across) in table {
        for section in [false, true] {
            if section && across.is_none() {
                continue;
            }
            let mut ui = Ui::new(&format!("views-{kind}-{section}"));
            ui.run(&format!("archbuilder.{command}"), params.clone());
            let element = only(&ui, &format!("archbuilder.{kind}"));
            let outline = archbuilder_model::pick::outline(&ui.snapshot(), &[], element);
            let heights: Vec<f64> = outline.iter().flatten().map(|p| p[2]).collect();
            let top = heights.iter().copied().fold(f64::NEG_INFINITY, f64::max);
            // A ramp is met half way up its rise, a railing at its rail.
            let top = match kind {
                "ramp" => 0.45,
                "railing" => 0.9,
                _ if top.is_finite() => top,
                _ => 0.0,
            };
            let (from, to) = if section {
                let view = ui.run(
                    "archbuilder.view.create_section",
                    json!({"start": [2.0, -3.0], "end": [2.0, 6.0]}),
                );
                let view = view["view"].as_str().unwrap().to_owned();
                ui.invoke(ui::OPEN_VIEW, json!({"view": view}));
                ui.frame(Vec::new(), Vec::new());
                let y = across.unwrap();
                ([2.0, y, top], [2.0, y + 1.0, top])
            } else {
                look(&mut ui, [2.0, 1.4, 30.0], [2.0, 1.5, 0.0]);
                ui.frame(Vec::new(), Vec::new());
                ([grab[0], grab[1], top], [grab[0], grab[1] + 1.0, top])
            };
            ui.select(&[element]);
            let before = values(&ui, element);
            drag(&mut ui, from, to);
            if ui.selection() != [element] || values(&ui, element) == before {
                let view = if section { "section" } else { "3d" };
                failed.push(format!("{kind} in {view} (top {top}): not moved"));
            }
        }
    }
    assert!(failed.is_empty(), "{failed:?}");
}

#[test]
fn a_selected_area_is_dragged_in_its_area_plan() {
    let mut ui = Ui::new("area-drag");
    room(&mut ui);
    let made = ui.run("archbuilder.area.create", json!({"points": [[3.0, 2.0]]}));
    let area: ObjectId = made["areas"][0].as_str().unwrap().parse().unwrap();
    let view = ui.run("archbuilder.view.create_area_plan", json!({}));
    let view = view["view"].as_str().unwrap().to_owned();
    ui.invoke(ui::OPEN_VIEW, json!({"view": view}));
    settle(&mut ui);
    ui.select(&[area]);
    let before = values(&ui, area);
    drag(&mut ui, [2.0, 1.0, 0.0], [3.0, 2.0, 0.0]);
    assert_eq!(ui.selection(), [area]);
    assert_ne!(values(&ui, area), before);
}

#[test]
fn a34_a_split_cuts_at_a_whole_step_and_selects_both_pieces() {
    let mut ui = Ui::new("a34");
    let w = wall(&mut ui, [0.0, 0.0], [5.0, 0.0]);
    far_out(&mut ui);
    ui.run(
        "archbuilder.door.place",
        json!({"wall": w.to_string(), "distance": 4.45}),
    );
    plan(&mut ui);
    ui.line("split");
    // A few millimeters off 3 m, under one step of the grid.
    let at = ui.screen([2.998, 0.03, 0.0]);
    ui.point(at);
    ui.button(at, PointerButton::Primary, true);
    ui.drop_at(at);
    ui.frame(Vec::new(), Vec::new());
    let snapshot = ui.snapshot();
    let pieces: Vec<_> = spatial::objects(&snapshot, WALL)
        .into_iter()
        .filter_map(|o| Some((o.id, archbuilder_model::wall::Wall::from_values(&o.values)?)))
        .filter(|(_, w)| w.start[1] == 0.0)
        .collect();
    let mut ends: Vec<[f64; 2]> = pieces.iter().map(|(_, w)| w.end).collect();
    ends.sort_by(|a, b| a[0].total_cmp(&b[0]));
    assert_eq!(ends, [[3.0, 0.0], [5.0, 0.0]]);
    let selected = ui.selection();
    assert_eq!(selected.len(), 2);
    assert!(pieces.iter().all(|(id, _)| selected.contains(id)));
}

/// Presses on `from` and moves to `to`, the button still held; both points of the model.
fn hold(ui: &mut Ui, from: [f64; 3], to: [f64; 3]) -> egui::Pos2 {
    let (from, to) = (ui.screen(from), ui.screen(to));
    ui.point(from);
    ui.button(from, PointerButton::Primary, true);
    ui.point(from.lerp(to, 0.5));
    ui.point(to);
    to
}

fn space(ui: &mut Ui, repeat: bool) {
    let key = egui::Event::Key {
        key: egui::Key::Space,
        physical_key: None,
        pressed: true,
        repeat,
        modifiers: egui::Modifiers::NONE,
    };
    ui.frame(vec![key, egui::Event::Text(" ".into())], Vec::new());
}

#[test]
fn a_change_of_view_with_the_button_held_ends_the_drag() {
    let mut ui = Ui::new("view-change");
    let w = wall(&mut ui, [0.0, 0.0], [6.0, 0.0]);
    far_out(&mut ui);
    plan(&mut ui);
    ui.select(&[w]);
    let before = ui.snapshot().revision();
    let to = hold(&mut ui, [3.0, 0.0, 0.0], [3.0, -0.5, 0.0]);
    ui.invoke(ui::OPEN_VIEW, json!({"view": "3d"}));
    ui.frame(Vec::new(), Vec::new());
    ui.drop_at(to);
    assert_eq!(ui.snapshot().revision(), before);
}

#[test]
fn a31_a_release_at_once_after_a_refused_move_changes_nothing_and_says_why() {
    let mut ui = Ui::new("a31-quick");
    let w = wall(&mut ui, [0.0, 0.0], [5.0, 0.0]);
    far_out(&mut ui);
    ui.run(
        "archbuilder.door.place",
        json!({"wall": w.to_string(), "distance": 4.45}),
    );
    plan(&mut ui);
    ui.select(&[w]);
    let before = ui.snapshot().revision();
    drag(&mut ui, [5.0, 0.0, 0.0], [4.5, 0.0, 0.0]);
    assert_eq!(ui.snapshot().revision(), before);
    let text = steady(&mut ui);
    assert!(text.contains("Door"), "{text}");
}

#[test]
fn a_held_space_acts_once_and_starts_nothing_after_the_release() {
    let mut ui = Ui::new("space-held");
    let walls = room(&mut ui);
    far_out(&mut ui);
    plan(&mut ui);
    ui.select(&walls[0..1]);
    let kept = values(&ui, walls[1]);
    let to = hold(&mut ui, [3.0, 0.0, 0.0], [3.0, -0.5, 0.0]);
    space(&mut ui, false);
    space(&mut ui, true);
    ui.drop_at(to);
    // Once: the neighbors are left where they are.
    assert_eq!(values(&ui, walls[1]), kept);
    let after = ui.snapshot().revision();
    let prompt = ui.prompt();
    space(&mut ui, true);
    assert_eq!(ui.snapshot().revision(), after);
    assert_eq!(ui.prompt(), prompt);
}

#[test]
fn a_drag_ends_when_what_it_holds_is_deleted() {
    let mut ui = Ui::new("held-gone");
    let w = wall(&mut ui, [0.0, 0.0], [6.0, 0.0]);
    far_out(&mut ui);
    plan(&mut ui);
    ui.select(&[w]);
    let to = hold(&mut ui, [3.0, 0.0, 0.0], [3.0, -0.5, 0.0]);
    ui.run("archbuilder.wall.delete", json!({"walls": [w.to_string()]}));
    ui.frame(Vec::new(), Vec::new());
    ui.frame(Vec::new(), Vec::new());
    let after = ui.snapshot().revision();
    let text = steady(&mut ui);
    assert!(text.contains("no longer there"), "{text}");
    ui.drop_at(to);
    assert_eq!(ui.snapshot().revision(), after);
}

#[test]
fn f4_names_the_next_snap_of_a_resting_drag() {
    let mut ui = Ui::new("f4-drag");
    wall(&mut ui, [0.0, 0.0], [6.0, 0.0]);
    let other = wall(&mut ui, [2.0, 3.0], [2.0, 1.0]);
    far_out(&mut ui);
    plan(&mut ui);
    ui.select(&[other]);
    hold(&mut ui, [2.0, 1.0, 0.0], [2.0, 0.11, 0.0]);
    let named = |ui: &mut Ui| {
        ui.frame(Vec::new(), Vec::new());
        let names = ["Nearest", "Meets", "End point", "face"];
        let said = ui.painted.iter();
        said.filter(|t| names.iter().any(|n| t.starts_with(n)))
            .cloned()
            .collect::<Vec<_>>()
    };
    assert_eq!(named(&mut ui).first().map(String::as_str), Some("Nearest"));
    ui.key(egui::Key::F4);
    let after = named(&mut ui);
    assert!(!after.iter().any(|t| t == "Nearest"), "{after:?}");
}

#[test]
fn space_on_a_moved_column_shows_no_wall_chip() {
    let mut ui = Ui::new("column-chip");
    ui.run("archbuilder.column.create", json!({"at": [2.0, 2.0]}));
    let column = only(&ui, "archbuilder.column");
    far_out(&mut ui);
    plan(&mut ui);
    ui.select(&[column]);
    hold(&mut ui, [2.0, 2.0, 0.0], [3.0, 2.0, 0.0]);
    space(&mut ui, false);
    ui.frame(Vec::new(), Vec::new());
    assert!(
        !ui.painted.iter().any(|t| t.contains("follow")),
        "{:?}",
        ui.painted
    );
}

#[test]
fn a_change_of_the_document_is_seen_by_a_resting_drag() {
    let mut ui = Ui::new("resting-change");
    let walls = room(&mut ui);
    plan(&mut ui);
    ui.select(&walls[1..2]);
    hold(&mut ui, [6.0, 2.0, 0.0], [3.0, 2.0, 0.0]);
    ui.frame(Vec::new(), Vec::new());
    assert_ne!(ui.cursor, egui::CursorIcon::NotAllowed);
    ui.run(
        "archbuilder.door.place",
        json!({"wall": walls[0].to_string(), "distance": 4.5}),
    );
    ui.frame(Vec::new(), Vec::new());
    ui.frame(Vec::new(), Vec::new());
    assert_eq!(
        ui.cursor,
        egui::CursorIcon::NotAllowed,
        "the door would be cut"
    );
}

/// A wall with a column standing in it, and where the offer's buttons are then drawn.
fn column_in_a_wall(ui: &mut Ui) -> (egui::Pos2, egui::Pos2) {
    wall(ui, [0.0, 0.0], [5.0, 0.0]);
    plan(ui);
    ui.run(
        "archbuilder.column.create",
        json!({"at": [2.5, 0.0], "section": "40x40"}),
    );
    settle(ui);
    let spot = ui.screen([2.5, 0.0, 0.0]);
    (
        spot + egui::vec2(-38.0, 34.0),
        spot + egui::vec2(38.0, 34.0),
    )
}

fn press(ui: &mut Ui, at: egui::Pos2) {
    ui.point(at);
    ui.button(at, PointerButton::Primary, true);
    ui.drop_at(at);
}

#[test]
fn a_column_dropped_into_a_wall_is_offered_a_join() {
    use archbuilder_model::bodies::{State, joins, overlaps};
    for (name, leave) in [("offer-join", false), ("offer-leave", true)] {
        let mut ui = Ui::new(name);
        let (join_button, leave_button) = column_in_a_wall(&mut ui);
        assert_eq!(overlaps(&ui.snapshot()).len(), 1);
        press(&mut ui, if leave { leave_button } else { join_button });
        let snapshot = ui.snapshot();
        let states: Vec<State> = joins(&snapshot).iter().map(|j| j.state).collect();
        let wanted = if leave { State::Leave } else { State::Joined };
        assert_eq!(states, [wanted], "{name}");
        assert!(overlaps(&snapshot).is_empty(), "{name}");
    }
}

#[test]
fn a_press_elsewhere_ends_the_join_offer() {
    let mut ui = Ui::new("offer-away");
    let (join_button, _) = column_in_a_wall(&mut ui);
    let elsewhere = ui.screen([1.0, -0.6, 0.0]);
    assert!(canvas(&mut ui).contains(elsewhere));
    press(&mut ui, elsewhere);
    press(&mut ui, join_button);
    assert!(archbuilder_model::bodies::joins(&ui.snapshot()).is_empty());
}

#[test]
fn a18_a_drag_on_the_selected_room_moves_only_its_label() {
    let mut ui = Ui::new("a18-label");
    let walls = room(&mut ui);
    let made = ui.run("archbuilder.room.place", json!({"points": [[3.0, 2.0]]}));
    let id: ObjectId = made["rooms"][0].as_str().unwrap().parse().unwrap();
    plan(&mut ui);
    let label = |ui: &mut Ui| {
        let view = archbuilder::plan_state::current(ui.app.active().unwrap()).unwrap();
        archbuilder_model::room_labels::labels(&ui.snapshot(), view)
            .into_iter()
            .find(|l| l.room == id)
            .unwrap()
    };
    ui.select(&[id]);
    let before = label(&mut ui);
    let kept = walls.iter().map(|w| values(&ui, *w)).collect::<Vec<_>>();
    drag(&mut ui, [2.0, 1.0, 0.0], [3.0, 2.0, 0.0]);
    let after = label(&mut ui);
    assert!(after.placed);
    for k in 0..2 {
        let by = after.at[k] - before.at[k];
        assert!((by - 1.0).abs() < 0.02, "{by}");
    }
    assert_eq!(
        walls.iter().map(|w| values(&ui, *w)).collect::<Vec<_>>(),
        kept
    );
    assert_eq!(ui.selection(), [id]);
}

/// Two walls whose ends are 14 cm apart, and where the button to join them is drawn.
fn open_corner(ui: &mut Ui) -> egui::Pos2 {
    wall(ui, [0.0, 0.0], [4.0, 0.0]);
    wall(ui, [4.1, 0.1], [4.1, 3.0]);
    far_out(ui);
    plan(ui);
    settle(ui);
    ui.screen([4.05, 0.05, 0.0]) + egui::vec2(0.0, 34.0)
}

#[test]
fn an_open_corner_is_marked_and_joined_by_its_button() {
    let mut ui = Ui::new("open-corner");
    let button = open_corner(&mut ui);
    ui.frame(Vec::new(), Vec::new());
    assert!(
        ui.painted.iter().any(|t| t.contains("apart")),
        "{:?}",
        ui.painted
    );
    press(&mut ui, button);
    let snapshot = ui.snapshot();
    let walls: Vec<_> = spatial::objects(&snapshot, WALL)
        .iter()
        .filter_map(|o| archbuilder_model::wall::Wall::from_values(&o.values))
        .collect();
    assert!(
        walls.iter().any(|w| w.end == [4.1, 0.0]) && walls.iter().any(|w| w.start == [4.1, 0.0]),
        "{walls:?}"
    );
    ui.frame(Vec::new(), Vec::new());
    assert!(!ui.painted.iter().any(|t| t.contains("apart")));
}

#[test]
fn an_open_corner_takes_no_press_while_a_tool_runs() {
    let mut ui = Ui::new("open-corner-tool");
    let button = open_corner(&mut ui);
    ui.line("wall");
    ui.frame(Vec::new(), Vec::new());
    assert!(!ui.painted.iter().any(|t| t.contains("apart")));
    press(&mut ui, button);
    let snapshot = ui.snapshot();
    let ends: Vec<_> = spatial::objects(&snapshot, WALL)
        .iter()
        .filter_map(|o| archbuilder_model::wall::Wall::from_values(&o.values))
        .map(|w| w.end)
        .collect();
    assert!(ends.contains(&[4.0, 0.0]), "{ends:?}");
}
