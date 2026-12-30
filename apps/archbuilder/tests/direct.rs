//! Direct manipulation, headless: the engine of `archbuilder::direct` driven with plan pointer
//! input against a real document. Each gesture is one command and so one undo step; a dragged
//! wall keeps its neighbors joined; Ctrl copies; an end handle moves one end; a door slides to
//! the edge of the clear span; the height handle and a typed dimension use the commands; Escape
//! leaves the document as it was; a press in empty space is left to the rubber band.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "tests"
)]

use std::sync::Arc;

use arc_base::ObjectId;
use arc_command::{Invocation, Invoker, Permission, Session, Surface};
use arc_doc::graph::Evaluators;
use arc_doc::{Document, DocumentConfig, Snapshot};
use arc_ui::DynamicEvent;
use archbuilder::direct::{Dim, Direct, Done, Frame, Grab, Input, Measure};
use archbuilder::snap::Kind;
use archbuilder_model::insert::{Insert, hosted};
use archbuilder_model::spatial;
use archbuilder_model::types::WALL;
use archbuilder_model::units::LengthUnit;
use archbuilder_model::wall::Wall;
use serde_json::{Value, json};

struct Rig {
    document: Document,
    registry: arc_command::Registry,
    session: Session,
}

const PPU: f64 = 100.0;

fn plan() -> Frame {
    Frame {
        ppu: PPU,
        right: [1.0, 0.0, 0.0],
        up: [0.0, 1.0, 0.0],
        forward: [0.0, 0.0, -1.0],
        eye: None,
        target_depth: 100.0,
        top: true,
    }
}

/// A view from the south, level: x to the right, z up.
fn side() -> Frame {
    Frame {
        right: [1.0, 0.0, 0.0],
        up: [0.0, 0.0, 1.0],
        forward: [0.0, 1.0, 0.0],
        top: false,
        ..plan()
    }
}

fn ray(frame: &Frame, p: [f64; 3]) -> ([f64; 3], [f64; 3]) {
    let f = frame.forward;
    (
        [
            p[0] - f[0] * 1.0e4,
            p[1] - f[1] * 1.0e4,
            p[2] - f[2] * 1.0e4,
        ],
        f,
    )
}

impl Rig {
    fn new() -> Self {
        let document = Document::open(
            Snapshot::empty(Arc::new(archbuilder_commands::types().unwrap())),
            Arc::new(Evaluators::new()),
            DocumentConfig {
                workers: 0,
                ..DocumentConfig::default()
            },
        )
        .unwrap();
        archbuilder_commands::install(&document);
        let rig = Self {
            document,
            registry: archbuilder_commands::registry().unwrap(),
            session: Session::new(Surface::Ui, [Permission::Read, Permission::Edit]),
        };
        rig.run("archbuilder.project.new", json!({})).unwrap();
        rig
    }

    fn run(&self, command: &str, params: Value) -> arc_base::Result<arc_command::Outcome> {
        self.run_on(command, params, &[])
    }

    fn run_on(
        &self,
        command: &str,
        params: Value,
        selection: &[ObjectId],
    ) -> arc_base::Result<arc_command::Outcome> {
        Invoker::new(&self.registry).invoke(
            &self.document,
            &self.session,
            Invocation {
                seed: 5,
                selection: selection.to_vec(),
                ..Invocation::new(command, params)
            },
        )
    }

    fn wall(&self, a: [f64; 2], b: [f64; 2]) -> ObjectId {
        self.run(
            "archbuilder.wall.create",
            json!({"start": a, "end": b, "height": 3.0}),
        )
        .unwrap();
        self.walls()
            .into_iter()
            .find(|(_, w)| w.start == a && w.end == b)
            .unwrap()
            .0
    }

    fn room(&self) -> Vec<ObjectId> {
        [
            ([0.0, 0.0], [6.0, 0.0]),
            ([6.0, 0.0], [6.0, 4.0]),
            ([6.0, 4.0], [0.0, 4.0]),
            ([0.0, 4.0], [0.0, 0.0]),
        ]
        .into_iter()
        .map(|(a, b)| self.wall(a, b))
        .collect()
    }

    fn walls(&self) -> Vec<(ObjectId, Wall)> {
        spatial::objects(&self.document.snapshot(), WALL)
            .iter()
            .filter_map(|o| Some((o.id, Wall::from_values(&o.values)?)))
            .collect()
    }

    fn wall_now(&self, id: ObjectId) -> Wall {
        self.walls().into_iter().find(|(i, _)| *i == id).unwrap().1
    }

    fn execute(&self, done: &Done, selection: &[ObjectId]) {
        for c in &done.commands {
            self.run_on(c.name, c.params.clone(), selection).unwrap();
        }
    }

    fn undo(&self) {
        self.document.undo().wait().unwrap();
    }
}

struct Pointer {
    frame: Frame,
    selection: Vec<ObjectId>,
    ctrl: bool,
}

impl Pointer {
    fn plan(selection: &[ObjectId]) -> Self {
        Self {
            frame: plan(),
            selection: selection.to_vec(),
            ctrl: false,
        }
    }

    /// The input at the plan point `at`, `z` high, `dx` pixels right and `dy` pixels up of it.
    fn at<'a>(&'a self, rig: &Rig, snapshot: &'a Snapshot, at: [f64; 2], z: f64) -> Input<'a> {
        let _ = rig;
        let p = [at[0], at[1], z];
        Input {
            snapshot,
            selection: &self.selection,
            frame: self.frame,
            ray: Some(ray(&self.frame, p)),
            pixel: [
                at[0] * PPU + 800.0 * p[2].signum().abs() * 0.0,
                -at[1] * PPU,
            ],
            at: Some(at),
            shift: false,
            ctrl: self.ctrl,
            free: false,
            session: archbuilder::snap::Session {
                grid: 0.01,
                datums: &[],
                datum_points: &[],
                rested: &[],
                held: None,
                skip: 0,
                unseen: &[],
            },
            unit: LengthUnit::Meter.into(),
            separator: '.',
            side: None,
            plan: None,
        }
    }
}

/// Presses at `from`, moves in steps to `to` and releases.
fn drag(
    rig: &Rig,
    direct: &mut Direct,
    pointer: &Pointer,
    from: [f64; 2],
    to: [f64; 2],
) -> Option<Done> {
    let snapshot = rig.document.snapshot();
    assert!(
        direct.press(&pointer.at(rig, &snapshot, from, 1.0)),
        "press claimed"
    );
    for k in 1..=4 {
        let t = f64::from(k) / 4.0;
        let p = [
            from[0] + (to[0] - from[0]) * t,
            from[1] + (to[1] - from[1]) * t,
        ];
        assert!(direct.moved(&pointer.at(rig, &snapshot, p, 1.0)));
    }
    direct.release(&pointer.at(rig, &snapshot, to, 1.0))
}

#[test]
fn dragging_the_right_wall_two_meters_keeps_the_room_closed_in_one_undo_step() {
    let rig = Rig::new();
    let room = rig.room();
    let mut direct = Direct::new();
    let before = rig.walls().len();
    let done = drag(
        &rig,
        &mut direct,
        &Pointer::plan(&room[1..2]),
        [6.0, 2.0],
        [8.0, 2.0],
    )
    .unwrap();
    assert_eq!(done.commands.len(), 1);
    assert_eq!(done.commands[0].name, "archbuilder.modify.move");
    rig.execute(&done, &room[1..2]);
    assert_eq!(rig.wall_now(room[1]).start, [8.0, 0.0]);
    assert_eq!(
        rig.wall_now(room[0]).end,
        [8.0, 0.0],
        "the bottom wall followed"
    );
    assert_eq!(
        rig.wall_now(room[2]).start,
        [8.0, 4.0],
        "the top wall followed"
    );
    assert_eq!(rig.walls().len(), before);
    rig.undo();
    assert_eq!(rig.wall_now(room[1]).start, [6.0, 0.0]);
    assert_eq!(rig.wall_now(room[0]).end, [6.0, 0.0]);
}

#[test]
fn a18_a_press_takes_hold_of_a_selected_element_only_and_areas_last() {
    let rig = Rig::new();
    let room = rig.room();
    rig.run("archbuilder.floor.create", json!({"picks": [[3.0, 2.0]]}))
        .unwrap();
    let floor = spatial::objects(&rig.document.snapshot(), archbuilder_model::types::FLOOR)[0].id;
    let snapshot = rig.document.snapshot();
    let drawn = [room[0], floor];
    let mut direct = Direct::new();
    let mut press = |selection: &[ObjectId], at: [f64; 2], shift: bool| {
        let pointer = Pointer::plan(selection);
        let claimed = direct.press(&Input {
            side: None,
            plan: Some(if at[1] > 1.0 { &drawn[1..] } else { &drawn }),
            shift,
            ..pointer.at(&rig, &snapshot, at, 0.0)
        });
        direct.cancel();
        claimed
    };
    assert!(!press(&[], [3.0, 0.0], false), "unselected wall: the box");
    assert!(press(&[room[0]], [3.0, 0.0], false));
    assert!(press(&[floor], [3.0, 2.0], false), "a selected floor moves");
    assert!(!press(&[floor], [3.0, 2.0], true), "Shift draws the box");
    assert!(
        !press(&[floor], [3.0, 0.0], false),
        "the wall on top is not selected"
    );
}

#[test]
fn the_release_moves_what_was_held_whatever_is_selected_by_then() {
    let rig = Rig::new();
    let room = rig.room();
    let snapshot = rig.document.snapshot();
    let mut direct = Direct::new();
    let held = Pointer::plan(&room[0..2]);
    assert!(direct.press(&held.at(&rig, &snapshot, [3.0, 0.0], 1.0)));
    let all = Pointer::plan(&room);
    assert!(direct.moved(&all.at(&rig, &snapshot, [3.0, -1.0], 1.0)));
    let done = direct
        .release(&all.at(&rig, &snapshot, [3.0, -1.0], 1.0))
        .unwrap();
    let ids: Vec<String> = room[0..2].iter().map(ToString::to_string).collect();
    assert_eq!(done.commands[0].params["objects"], json!(ids));
}

#[test]
fn a_room_goes_along_only_with_the_walls_around_it() {
    let rig = Rig::new();
    let walls = rig.room();
    rig.run("archbuilder.room.place", json!({"points": [[3.0, 2.0]]}))
        .unwrap();
    let snapshot = rig.document.snapshot();
    let room = spatial::objects(&snapshot, archbuilder_model::types::ROOM)[0].id;
    let held = |others: &[ObjectId]| {
        let selection: Vec<ObjectId> = others.iter().copied().chain([room]).collect();
        let pointer = Pointer::plan(&selection);
        let mut direct = Direct::new();
        assert!(direct.press(&pointer.at(&rig, &snapshot, [3.0, 0.0], 1.0)));
        direct.moved(&pointer.at(&rig, &snapshot, [3.0, -1.0], 1.0));
        let done = direct
            .release(&pointer.at(&rig, &snapshot, [3.0, -1.0], 1.0))
            .unwrap();
        let ids = done.commands[0].params["objects"].as_array().unwrap();
        ids.iter().any(|v| v == &json!(room.to_string()))
    };
    assert!(!held(&walls[0..1]));
    assert!(held(&walls));
}

#[test]
fn a30_a_short_slip_of_the_pointer_runs_nothing() {
    let rig = Rig::new();
    let room = rig.room();
    let mut direct = Direct::new();
    let mut pointer = Pointer::plan(&room[0..1]);
    pointer.ctrl = true;
    let snapshot = rig.document.snapshot();
    // 5 pixels: beyond the viewport's click travel, short of a drag.
    assert!(direct.press(&pointer.at(&rig, &snapshot, [3.0, 0.0], 1.0)));
    assert!(direct.moved(&pointer.at(&rig, &snapshot, [3.05, 0.0], 1.0)));
    assert!(!direct.dragging());
    let done = direct.release(&pointer.at(&rig, &snapshot, [3.05, 0.0], 1.0));
    assert!(done.is_none());
    assert!(direct.take_click(), "the controller reports the click");
    assert!(!direct.take_swallow());
}

#[test]
fn the_grabbed_face_of_a_wall_snaps_to_the_face_of_another() {
    let rig = Rig::new();
    let still = rig.wall([0.0, 0.0], [4.0, 0.0]);
    let moved = rig.wall([0.0, 1.0], [4.0, 1.0]);
    let selection = [moved];
    let snapshot = rig.document.snapshot();
    let pointer = Pointer::plan(&selection);
    let mut direct = Direct::new();
    // Taken by its lower face (y = 0.9) and brought near the other wall's upper face (y = 0.1):
    // the faces meet, although the pointer is nowhere near a whole step.
    assert!(direct.press(&pointer.at(&rig, &snapshot, [2.0, 0.9], 0.0)));
    assert!(direct.moved(&pointer.at(&rig, &snapshot, [2.1, 0.13], 0.0)));
    let (grab, kind, at) = direct.snapped().unwrap();
    assert_eq!(grab, Some(Grab::Face));
    assert_eq!(kind, Kind::Face);
    assert!((at.y - 0.1).abs() < 1.0e-9, "{at:?}");
    let done = direct
        .release(&pointer.at(&rig, &snapshot, [2.1, 0.13], 0.0))
        .unwrap();
    rig.execute(&done, &selection);
    let start = |id| {
        rig.walls()
            .into_iter()
            .find(|(o, _)| *o == id)
            .unwrap()
            .1
            .start
    };
    assert!((start(moved)[1] - 0.2).abs() < 1.0e-9, "{:?}", start(moved));
    assert!(start(still)[1].abs() < 1.0e-9);
}

/// Room R of the specification: walls A to D, 5 by 4 meters.
fn room_r(rig: &Rig) -> [ObjectId; 4] {
    [
        ([0.0, 0.0], [5.0, 0.0]),
        ([5.0, 0.0], [5.0, 4.0]),
        ([5.0, 4.0], [0.0, 4.0]),
        ([0.0, 4.0], [0.0, 0.0]),
    ]
    .map(|(a, b)| rig.wall(a, b))
}

fn ends(rig: &Rig, id: ObjectId) -> [[f64; 2]; 2] {
    let wall = rig.walls().into_iter().find(|(o, _)| *o == id).unwrap().1;
    [wall.start, wall.end]
}

/// Drags the end of wall A at (5, 0) to (4, 0), with or without Space, and releases.
fn drag_the_end_of_a(toggled: bool) -> (Rig, [ObjectId; 4], archbuilder::direct::Chip) {
    let rig = Rig::new();
    let walls = room_r(&rig);
    let selection = [walls[0]];
    let snapshot = rig.document.snapshot();
    let pointer = Pointer::plan(&selection);
    let mut direct = Direct::new();
    assert!(direct.press(&pointer.at(&rig, &snapshot, [5.0, 0.0], 0.0)));
    assert!(direct.moved(&pointer.at(&rig, &snapshot, [4.0, 0.0], 0.0)));
    if toggled {
        assert!(direct.toggle());
        assert!(direct.moved(&pointer.at(&rig, &snapshot, [4.0, 0.0], 0.0)));
    }
    let chip = direct.chip().unwrap();
    let done = direct
        .release(&pointer.at(&rig, &snapshot, [4.0, 0.0], 0.0))
        .unwrap();
    rig.execute(&done, &selection);
    (rig, walls, chip)
}

#[test]
fn a01_the_end_drag_changes_the_held_wall_and_the_chip_counts_one_opening() {
    let (rig, [a, b, ..], chip) = drag_the_end_of_a(false);
    assert_eq!((chip.follows, chip.opens, chip.toggled), (0, 1, false));
    assert_eq!(ends(&rig, a), [[0.0, 0.0], [4.0, 0.0]]);
    assert_eq!(ends(&rig, b), [[5.0, 0.0], [5.0, 4.0]]);
}

#[test]
fn a02_space_takes_the_corner_along() {
    let (rig, [a, b, c, _], chip) = drag_the_end_of_a(true);
    assert!(chip.toggled && chip.opens == 0, "{chip:?}");
    assert_eq!(ends(&rig, a), [[0.0, 0.0], [4.0, 0.0]]);
    assert_eq!(ends(&rig, b), [[4.0, 0.0], [4.0, 4.0]]);
    assert_eq!(ends(&rig, c), [[4.0, 4.0], [0.0, 4.0]]);
}

#[test]
fn a07_a_whole_move_of_a_joined_wall_is_locked_and_labels_the_real_offset() {
    let rig = Rig::new();
    let [a, b, ..] = room_r(&rig);
    let selection = [a];
    let snapshot = rig.document.snapshot();
    let pointer = Pointer::plan(&selection);
    let mut direct = Direct::new();
    assert!(direct.press(&pointer.at(&rig, &snapshot, [2.5, 0.0], 0.0)));
    assert!(direct.moved(&pointer.at(&rig, &snapshot, [3.2, -0.5], 0.0)));
    let shown = format!(
        "{:?}",
        direct.overlays(
            &snapshot,
            &selection,
            &plan(),
            LengthUnit::Meter.into(),
            '.'
        )
    );
    assert!(shown.contains("\"0.5 m\""), "{shown}");
    let done = direct
        .release(&pointer.at(&rig, &snapshot, [3.2, -0.5], 0.0))
        .unwrap();
    rig.execute(&done, &selection);
    assert_eq!(ends(&rig, a), [[0.0, -0.5], [5.0, -0.5]]);
    assert_eq!(ends(&rig, b), [[5.0, -0.5], [5.0, 4.0]]);
}

#[test]
fn the_middle_handle_of_a_curved_wall_changes_its_radius_between_the_same_ends() {
    let rig = Rig::new();
    let wall = rig.wall([0.0, 0.0], [4.0, 0.0]);
    rig.run(
        "archbuilder.wall.set_arc",
        json!({"walls": [wall.to_string()], "through": [2.0, 1.0]}),
    )
    .unwrap();
    let selection = [wall];
    let snapshot = rig.document.snapshot();
    let pointer = Pointer::plan(&selection);
    let mut direct = Direct::new();
    assert!(direct.press(&pointer.at(&rig, &snapshot, [2.0, 1.0], 0.0)));
    assert!(direct.moved(&pointer.at(&rig, &snapshot, [2.0, 2.0], 0.0)));
    let ([radius, sweep, length], _) = direct.arc_readout().unwrap();
    // Through (2, 2): a half circle of radius 2.
    assert!((radius - 2.0).abs() < 1.0e-9, "{radius}");
    assert!((sweep - std::f64::consts::PI).abs() < 1.0e-9, "{sweep}");
    assert!(
        (length - 2.0 * std::f64::consts::PI).abs() < 1.0e-9,
        "{length}"
    );
    let done = direct
        .release(&pointer.at(&rig, &snapshot, [2.0, 2.0], 0.0))
        .unwrap();
    rig.execute(&done, &selection);
    assert_eq!(ends(&rig, wall), [[0.0, 0.0], [4.0, 0.0]]);
}

#[test]
fn a13_a_selected_column_drags_with_its_distances_to_the_nearest_faces() {
    let rig = Rig::new();
    rig.room();
    rig.run(
        "archbuilder.column.create",
        json!({"at": [2.0, 2.0], "section": "40x40"}),
    )
    .unwrap();
    let snapshot = rig.document.snapshot();
    let column = spatial::objects(&snapshot, "archbuilder.column")[0].id;
    let drawn = [column];
    let selection = [column];
    let pointer = Pointer::plan(&selection);
    let at = |p: [f64; 2]| Input {
        side: None,
        plan: Some(&drawn),
        ..pointer.at(&rig, &snapshot, p, 0.0)
    };
    let mut direct = Direct::new();
    assert!(direct.press(&at([2.0, 2.0])));
    assert!(direct.moved(&at([3.0, 2.0])));
    let shown = direct.overlays(
        &snapshot,
        &selection,
        &plan(),
        LengthUnit::Meter.into(),
        '.',
    );
    let text = format!("{shown:?}");
    // Gaps from the moved column to the faces of the 20 cm walls, one per plan axis.
    assert!(text.contains("2.7 m") && text.contains("1.7 m"), "{text}");
    let done = direct.release(&at([3.0, 2.0])).unwrap();
    assert_eq!(done.commands[0].name, "archbuilder.modify.move");
    rig.execute(&done, &selection);
    let moved = archbuilder_model::pick::outline(&rig.document.snapshot(), &[], column);
    let low = moved
        .iter()
        .flatten()
        .map(|p| p[0])
        .fold(f64::MAX, f64::min);
    assert!((low - 2.8).abs() < 1e-6, "{low}");
}

#[test]
fn a18_a_diagonal_drag_moves_both_axes_by_whole_grid_steps() {
    let rig = Rig::new();
    rig.run(
        "archbuilder.column.create",
        json!({"at": [2.0, 2.0], "section": "40x40"}),
    )
    .unwrap();
    let snapshot = rig.document.snapshot();
    let column = spatial::objects(&snapshot, "archbuilder.column")[0].id;
    let (drawn, selection) = ([column], [column]);
    let pointer = Pointer::plan(&selection);
    let at = |p: [f64; 2]| Input {
        side: None,
        plan: Some(&drawn),
        ..pointer.at(&rig, &snapshot, p, 0.0)
    };
    let mut direct = Direct::new();
    assert!(direct.press(&at([2.0, 2.0])));
    assert!(direct.moved(&at([2.993, 3.001])));
    let done = direct.release(&at([2.993, 3.001])).unwrap();
    let by = &done.commands[0].params["displacement"];
    for k in 0..2 {
        assert!((by[k].as_f64().unwrap() - 1.0).abs() < 1.0e-9, "{by}");
    }
}

#[test]
fn a32_the_modifier_alone_turns_the_preview_into_a_copy() {
    let rig = Rig::new();
    let room = rig.room();
    let mut direct = Direct::new();
    let mut pointer = Pointer::plan(&room[0..1]);
    let snapshot = rig.document.snapshot();
    assert!(direct.press(&pointer.at(&rig, &snapshot, [3.0, 0.0], 0.0)));
    assert!(direct.moved(&pointer.at(&rig, &snapshot, [3.0, -2.0], 0.0)));
    assert_eq!(direct.command().unwrap().name, "archbuilder.modify.move");
    pointer.ctrl = true;
    assert!(direct.moved(&pointer.at(&rig, &snapshot, [3.0, -2.0], 0.0)));
    assert_eq!(direct.command().unwrap().name, "archbuilder.modify.copy");
    assert_eq!(
        direct.icon(&room[0..1]),
        Some(arc_ui::egui::CursorIcon::Copy)
    );
}

#[test]
fn a_refused_drag_shows_why_and_runs_nothing() {
    let rig = Rig::new();
    let room = rig.room();
    let mut direct = Direct::new();
    let pointer = Pointer::plan(&room[1..2]);
    let snapshot = rig.document.snapshot();
    assert!(direct.press(&pointer.at(&rig, &snapshot, [6.0, 2.0], 0.0)));
    assert!(direct.moved(&pointer.at(&rig, &snapshot, [8.0, 2.0], 0.0)));
    direct.judge(Some("no room for the door".to_owned()));
    assert!(direct.command().is_some(), "asking again stays possible");
    let shown = direct.overlays(
        &snapshot,
        &room[1..2],
        &plan(),
        LengthUnit::Meter.into(),
        '.',
    );
    assert!(format!("{shown:?}").contains("no room for the door"));
    assert!(
        direct
            .release(&pointer.at(&rig, &snapshot, [8.0, 2.0], 0.0))
            .is_none()
    );
}

#[test]
fn the_live_distances_go_to_the_nearest_face_on_each_axis() {
    let wall = |x0: f64, y0: f64, x1: f64, y1: f64| vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1]];
    let walls = [
        wall(-0.1, 0.0, 0.1, 4.0),
        wall(5.9, 0.0, 6.1, 4.0),
        wall(0.0, -0.1, 6.0, 0.1),
    ];
    let found = archbuilder::direct::clearances([1.0, 1.0], [2.0, 2.0], &walls);
    assert_eq!(found, [[[1.0, 1.5], [0.1, 1.5]], [[1.5, 1.0], [1.5, 0.1]]]);
}

#[test]
fn ctrl_at_release_copies() {
    let rig = Rig::new();
    let room = rig.room();
    let mut direct = Direct::new();
    let mut pointer = Pointer::plan(&room[0..1]);
    pointer.ctrl = true;
    let done = drag(&rig, &mut direct, &pointer, [3.0, 0.0], [3.0, -2.0]).unwrap();
    assert_eq!(done.commands[0].name, "archbuilder.modify.copy");
    rig.execute(&done, &room[0..1]);
    assert_eq!(rig.walls().len(), 5);
    assert_eq!(
        rig.wall_now(room[0]).start,
        [0.0, 0.0],
        "the original stays"
    );
}

#[test]
fn escape_during_a_drag_changes_nothing() {
    let rig = Rig::new();
    let room = rig.room();
    let mut direct = Direct::new();
    let pointer = Pointer::plan(&room[1..2]);
    let snapshot = rig.document.snapshot();
    assert!(direct.press(&pointer.at(&rig, &snapshot, [6.0, 2.0], 1.0)));
    assert!(direct.moved(&pointer.at(&rig, &snapshot, [8.0, 2.0], 1.0)));
    assert!(direct.dragging());
    assert!(direct.cancel());
    assert!(
        direct
            .release(&pointer.at(&rig, &snapshot, [8.0, 2.0], 1.0))
            .is_none()
    );
    assert_eq!(rig.wall_now(room[1]).start, [6.0, 0.0]);
}

#[test]
fn a_press_in_empty_space_is_left_to_the_rubber_band() {
    let rig = Rig::new();
    let room = rig.room();
    let mut direct = Direct::new();
    let pointer = Pointer::plan(&room[1..2]);
    let snapshot = rig.document.snapshot();
    assert!(!direct.press(&pointer.at(&rig, &snapshot, [3.0, 2.0], 1.0)));
    assert!(!direct.press(&pointer.at(&rig, &snapshot, [20.0, 20.0], 1.0)));
}

#[test]
fn dragging_an_end_handle_onto_another_wall_end_makes_a_new_corner() {
    let rig = Rig::new();
    let a = rig.wall([0.0, 0.0], [4.0, 0.0]);
    let b = rig.wall([6.0, 0.0], [6.0, 3.0]);
    let mut direct = Direct::new();
    let pointer = Pointer::plan(&[a]);
    let done = drag(&rig, &mut direct, &pointer, [4.0, 0.0], [6.02, 0.01]).unwrap();
    assert_eq!(done.commands[0].name, "archbuilder.wall.move_end");
    rig.execute(&done, &[a]);
    assert_eq!(
        rig.wall_now(a).end,
        [6.0, 0.0],
        "snapped to the end of the other wall"
    );
    assert_eq!(rig.wall_now(a).start, [0.0, 0.0]);
    assert_eq!(rig.wall_now(b).start, [6.0, 0.0]);
    rig.undo();
    assert_eq!(rig.wall_now(a).end, [4.0, 0.0]);
}

#[test]
fn a_door_dragged_alone_slides_and_stops_at_the_end_of_the_clear_span() {
    let rig = Rig::new();
    let wall = rig.wall([0.0, 0.0], [10.0, 0.0]);
    rig.run(
        "archbuilder.door.place",
        json!({"wall": wall, "distance": 2.0}),
    )
    .unwrap();
    let door = hosted(&rig.document.snapshot(), wall)[0].0.id;
    let mut direct = Direct::new();
    let pointer = Pointer::plan(&[door]);
    let done = drag(&rig, &mut direct, &pointer, [2.0, 0.0], [30.0, 0.0]).unwrap();
    rig.execute(&done, &[door]);
    let snapshot = rig.document.snapshot();
    let item = Insert::of(&snapshot, &spatial::get(&snapshot, door).unwrap()).unwrap();
    assert!(
        item.distance > 9.0 && item.extent().1 <= 10.0 - 0.01,
        "{}",
        item.distance
    );
    rig.undo();
    let snapshot = rig.document.snapshot();
    let item = Insert::of(&snapshot, &spatial::get(&snapshot, door).unwrap()).unwrap();
    assert!((item.distance - 2.0).abs() < 1e-9);
}

#[test]
fn the_top_handle_sets_the_height_in_a_view_from_the_side() {
    let rig = Rig::new();
    let wall = rig.wall([0.0, 0.0], [6.0, 0.0]);
    let mut direct = Direct::new();
    let pointer = Pointer {
        frame: side(),
        selection: vec![wall],
        ctrl: false,
    };
    let snapshot = rig.document.snapshot();
    let at = |z: f64| Input {
        pixel: [300.0, 800.0 - z * PPU],
        ray: Some(ray(&pointer.frame, [3.0, 0.0, z])),
        ..pointer.at(&rig, &snapshot, [3.0, 0.0], z)
    };
    assert!(direct.press(&at(3.0)));
    assert!(direct.moved(&at(3.5)));
    assert!(direct.moved(&at(4.02)));
    let done = direct.release(&at(4.02)).unwrap();
    assert_eq!(done.commands[0].name, "archbuilder.property.set");
    rig.execute(&done, &[wall]);
    assert!((rig.wall_now(wall).height - 4.0).abs() < 1e-9);
    rig.undo();
    assert!((rig.wall_now(wall).height - 3.0).abs() < 1e-9);
}

#[test]
fn the_edges_of_a_window_are_dragged_in_the_plan_and_in_an_elevation() {
    let rig = Rig::new();
    let wall = rig.wall([0.0, 0.0], [6.0, 0.0]);
    rig.run(
        "archbuilder.window.place",
        json!({"wall": wall, "distance": 3.0, "width": 1.0, "height": 1.2, "sill": 0.9}),
    )
    .unwrap();
    let window = hosted(&rig.document.snapshot(), wall)[0].0.id;
    let sizes = || {
        let snapshot = rig.document.snapshot();
        let item = Insert::of(&snapshot, &spatial::get(&snapshot, window).unwrap()).unwrap();
        [item.distance, item.width, item.sill, item.height]
    };
    let same = |b: [f64; 4]| {
        let a = sizes();
        assert!((0..4).all(|k| (a[k] - b[k]).abs() < 1e-9), "{a:?} {b:?}");
    };
    // In the plan the right jamb goes out, the left one stays.
    let mut direct = Direct::new();
    let done = drag(
        &rig,
        &mut direct,
        &Pointer::plan(&[window]),
        [3.5, 0.0],
        [4.02, 0.3],
    )
    .unwrap();
    assert_eq!(done.commands[0].name, "archbuilder.insert.move_edge");
    rig.execute(&done, &[window]);
    same([3.25, 1.5, 0.9, 1.2]);
    // In an elevation there is no ray: the pointer has a place on its plane.
    let pull = |from: [f64; 2], to: [f64; 2]| {
        let mut direct = Direct::new();
        let pointer = Pointer {
            frame: side(),
            selection: vec![window],
            ctrl: false,
        };
        let snapshot = rig.document.snapshot();
        let found = [window];
        let at = |p: [f64; 2]| Input {
            pixel: [p[0] * PPU, -p[1] * PPU],
            ray: None,
            free: true,
            side: Some(p[1]),
            plan: Some(&found),
            ..pointer.at(&rig, &snapshot, [p[0], 0.0], p[1])
        };
        assert!(direct.press(&at(from)));
        assert!(direct.moved(&at(to)));
        let done = direct.release(&at(to)).unwrap();
        assert_eq!(done.commands[0].name, "archbuilder.insert.move_edge");
        rig.execute(&done, &[window]);
    };
    pull([3.25, 2.1], [3.3, 2.41]);
    same([3.25, 1.5, 0.9, 1.5]);
    pull([3.25, 0.9], [3.2, 0.39]);
    same([3.25, 1.5, 0.4, 2.0]);
    pull([2.5, 1.4], [2.0, 1.4]);
    same([3.0, 2.0, 0.4, 2.0]);
    rig.undo();
    same([3.25, 1.5, 0.4, 2.0]);
}

/// The element a command creates, named `key` in its result.
fn create(rig: &Rig, command: &str, params: Value, key: &str) -> ObjectId {
    let value = rig.run(command, params).unwrap().value;
    value[key].as_str().unwrap().parse().unwrap()
}

/// A plan engine with one element selected, as the controller drives it.
struct Dimensions<'a> {
    rig: &'a Rig,
    selection: [ObjectId; 1],
    snapshot: Snapshot,
    direct: Direct,
}

impl<'a> Dimensions<'a> {
    fn of(rig: &'a Rig, selected: ObjectId) -> Self {
        Self {
            rig,
            selection: [selected],
            snapshot: rig.document.snapshot(),
            direct: Direct::new(),
        }
    }

    fn all(&self) -> Vec<Dim> {
        let units = LengthUnit::Meter.into();
        self.direct
            .measured(&self.snapshot, &self.selection, &plan(), units, '.')
    }

    fn one(&self, wanted: fn(Measure) -> bool) -> Dim {
        self.all().into_iter().find(|d| wanted(d.measure)).unwrap()
    }

    /// Presses and releases at the plan point `at`.
    fn click(&mut self, at: [f64; 2]) -> Option<Done> {
        let pointer = Pointer::plan(&self.selection);
        let input = || pointer.at(self.rig, &self.snapshot, at, 0.0);
        assert!(self.direct.press(&input()), "{at:?}");
        let done = self.direct.release(&input());
        assert!(self.direct.take_swallow());
        done
    }

    /// Clicks the value of `dim`, types `text` and presses Enter.
    fn enter(&mut self, dim: &Dim, text: Option<&str>) -> Option<Done> {
        let at = dim.anchor(&plan());
        assert!(self.click([at[0] + 0.1, at[1] + 0.15]).is_none());
        assert!(self.direct.input().is_some());
        if let Some(text) = text {
            let typed = DynamicEvent::Edited {
                index: 0,
                text: text.into(),
            };
            assert!(self.direct.edited(&typed).is_none());
        }
        let done = self.direct.edited(&DynamicEvent::Enter { index: 0 });
        assert!(self.direct.input().is_none());
        done
    }
}

fn gap(m: Measure) -> bool {
    m == Measure::Gap
}

fn run_of(m: Measure) -> bool {
    matches!(m, Measure::Length { .. })
}

fn near(a: [f64; 2], b: [f64; 2]) -> bool {
    (a[0] - b[0]).hypot(a[1] - b[1]) < 1.0e-9
}

#[test]
fn a09_a_typed_length_keeps_the_joined_end() {
    let rig = Rig::new();
    let a = rig.wall([0.0, 0.0], [5.0, 0.0]);
    let b = rig.wall([5.0, 0.0], [5.0, 4.0]);
    let mut ui = Dimensions::of(&rig, a);
    let length = ui.one(run_of);
    assert_eq!(length.measure, Measure::Length { fixed: 1 });
    let done = ui.enter(&length, Some("4.2")).unwrap();
    rig.execute(&done, &[a]);
    assert!(
        near(rig.wall_now(a).start, [0.8, 0.0]),
        "{:?}",
        rig.wall_now(a)
    );
    assert!(near(rig.wall_now(b).start, [5.0, 0.0]));
}

#[test]
fn a10_a_typed_length_keeps_the_end_far_from_the_click_and_the_arrow_swaps_it() {
    let rig = Rig::new();
    let room = rig.room();
    let a = room[0];
    let mut ui = Dimensions::of(&rig, a);
    // The click that selected the wall was near its end.
    let pointer = Pointer::plan(&[]);
    assert!(
        !ui.direct
            .press(&pointer.at(&rig, &ui.snapshot, [5.5, 0.0], 0.0))
    );
    let length = ui.one(run_of);
    assert_eq!(length.measure, Measure::Length { fixed: 0 });
    let (_, arrow) = length.drawn(&plan());
    assert!(ui.click(arrow).is_none());
    assert_eq!(ui.one(run_of).measure, Measure::Length { fixed: 1 });
    let done = ui.enter(&ui.one(run_of), Some("6.3")).unwrap();
    rig.execute(&done, &[a]);
    assert!(
        near(rig.wall_now(a).start, [-0.3, 0.0]),
        "{:?}",
        rig.wall_now(a)
    );
    assert!(near(rig.wall_now(room[1]).start, [6.0, 0.0]), "B stays");
}

#[test]
fn a11_the_clear_distance_is_face_to_face_and_typing_it_moves_the_wall() {
    let rig = Rig::new();
    let room = rig.room();
    let a = room[0];
    let mut ui = Dimensions::of(&rig, a);
    let clear = ui.one(gap);
    let t = 4.0 - clear.value();
    assert!(t > 0.05, "less than between the center lines");
    assert!(ui.enter(&clear, None).is_none(), "untouched: nothing");
    let done = ui.enter(&clear, Some("4")).unwrap();
    rig.execute(&done, &[a]);
    assert!((rig.wall_now(a).start[1] - (clear.value() - 4.0)).abs() < 1.0e-9);
}

#[test]
fn an_end_dot_steps_to_the_center_lines_and_is_dragged_to_another_reference() {
    let rig = Rig::new();
    let room = rig.room();
    let mut ui = Dimensions::of(&rig, room[0]);
    let face = ui.one(gap).value();
    // A click on each dot: from the near faces to the center lines.
    for end in [0, 1] {
        let dim = ui.one(gap);
        let (a, b) = dim.drawn(&plan());
        assert!(ui.click([a, b][end]).is_none());
    }
    assert!((ui.one(gap).value() - 4.0).abs() < 1.0e-9);
    // The reference end dragged onto the wall's own far corner of the room.
    let dim = ui.one(gap);
    let (from, _) = dim.drawn(&plan());
    let pointer = Pointer::plan(&ui.selection);
    let to = [6.0, 2.0];
    assert!(ui.direct.press(&pointer.at(&rig, &ui.snapshot, from, 0.0)));
    assert!(ui.direct.moved(&pointer.at(&rig, &ui.snapshot, to, 0.0)));
    assert!(
        ui.direct
            .release(&pointer.at(&rig, &ui.snapshot, to, 0.0))
            .is_none()
    );
    let dragged = ui.one(gap).value();
    assert!(
        (dragged - 4.0).abs() > 0.5 && (dragged - face).abs() > 0.5,
        "{dragged}"
    );
    // Another selection forgets the choice.
    let mut other = Dimensions::of(&rig, room[0]);
    other.direct = ui.direct;
    other.direct.cancel();
    assert!(
        !other
            .direct
            .press(&Pointer::plan(&[]).at(&rig, &other.snapshot, [9.0, 9.0], 0.0))
    );
    assert!((other.one(gap).value() - face).abs() < 1.0e-9);
}

#[test]
fn the_keep_mark_makes_the_dimension_permanent_in_the_plan_view() {
    let rig = Rig::new();
    let room = rig.room();
    let mut ui = Dimensions::of(&rig, room[0]);
    let storey = spatial::objects(&ui.snapshot, "archbuilder.storey")[0].id;
    ui.direct.set_references(Some(storey), false, &[]);
    let clear = ui.one(gap);
    let at = clear.anchor(&plan());
    // Right of the value's plate, level with it.
    let width = 7.0 * clear.text(LengthUnit::Meter.into(), '.').len() as f64;
    let mark = [at[0] + (24.0 + width) / PPU, at[1] + 15.0 / PPU];
    let done = ui.click(mark).unwrap();
    rig.execute(&done, &[room[0]]);
    let snapshot = rig.document.snapshot();
    let kept = spatial::objects(&snapshot, archbuilder_model::types::ANNOTATION).len();
    assert_eq!(kept, 1);
}

#[test]
fn a_column_shows_the_faces_along_its_axes_and_typing_moves_it() {
    let rig = Rig::new();
    let room = rig.room();
    let column = create(
        &rig,
        "archbuilder.column.create",
        json!({"at": [2.0, 1.0]}),
        "member",
    );
    let mut ui = Dimensions::of(&rig, column);
    let found = ui.all();
    assert_eq!(found.len(), 4, "a wall face in each direction");
    let left = found
        .into_iter()
        .find(|d| d.fixed[0] < d.moving[0] - 0.1)
        .unwrap();
    let done = ui.enter(&left, Some("1")).unwrap();
    rig.execute(&done, &[column]);
    let after = Dimensions::of(&rig, column);
    assert!(
        after
            .all()
            .iter()
            .any(|d| d.fixed[0] < d.moving[0] && (d.value() - 1.0).abs() < 1.0e-9)
    );
    let _ = room;
}

#[test]
fn an_opening_measures_to_the_next_opening_and_shows_its_width() {
    let rig = Rig::new();
    let wall = rig.wall([0.0, 0.0], [6.0, 0.0]);
    let door = |at: f64| {
        create(
            &rig,
            "archbuilder.door.place",
            json!({"wall": wall.to_string(), "distance": at}),
            "insert",
        )
    };
    let (first, second) = (door(1.0), door(4.0));
    let ui = Dimensions::of(&rig, second);
    let found = ui.all();
    let values: Vec<f64> = found.iter().map(Dim::value).collect();
    let width = found.iter().find(|d| d.measure == Measure::Width).unwrap();
    assert!((width.value() - 0.9).abs() < 1.0e-9);
    // From the first door's edge, and to the wall's end face.
    assert!((values[0] - (3.0 - 0.9)).abs() < 1.0e-9, "{values:?}");
    assert!((values[1] - (6.0 - 4.45)).abs() < 1.0e-9, "{values:?}");
    let _ = first;
}

#[test]
fn a_wall_end_that_would_leave_a_door_outside_is_refused_naming_it() {
    let rig = Rig::new();
    let wall = rig.wall([0.0, 0.0], [10.0, 0.0]);
    rig.run(
        "archbuilder.door.place",
        json!({"wall": wall, "distance": 9.0}),
    )
    .unwrap();
    let error = rig
        .run(
            "archbuilder.wall.move_end",
            json!({"wall": wall.to_string(), "end": "end", "to": [5.0, 0.0]}),
        )
        .unwrap_err();
    assert_eq!(error.code(), "ab.model.insert_outside");
    assert_eq!(rig.wall_now(wall).end, [10.0, 0.0]);
    // Moving the start keeps the opening where it is along the wall, from the far end.
    rig.run(
        "archbuilder.wall.move_end",
        json!({"wall": wall.to_string(), "end": "start", "to": [2.0, 0.0]}),
    )
    .unwrap();
    let snapshot = rig.document.snapshot();
    let door = &hosted(&snapshot, wall)[0].1;
    assert!((door.distance - 7.0).abs() < 1e-9);
}

fn floor_area(rig: &Rig) -> f64 {
    let snapshot = rig.document.snapshot();
    let floor = spatial::objects(&snapshot, archbuilder_model::types::FLOOR)
        .into_iter()
        .next()
        .unwrap();
    let boundary = archbuilder_model::floor::Floor::from_values(&floor.values)
        .and_then(|f| f.boundary_in(&snapshot))
        .expect("the floor has a boundary");
    boundary.check().expect("the boundary is valid");
    let ring = &boundary.loops[0];
    (0..ring.len())
        .map(|k| {
            let (a, b) = (ring[k], ring[(k + 1) % ring.len()]);
            a[0] * b[1] - b[0] * a[1]
        })
        .sum::<f64>()
        .abs()
        / 2.0
}

#[test]
fn dragging_a_joined_end_changes_the_held_wall_only_and_undo_restores_the_floor() {
    let rig = Rig::new();
    let room = rig.room();
    rig.run("archbuilder.floor.create", json!({"picks": [[3.0, 2.0]]}))
        .unwrap();
    let before = floor_area(&rig);
    let mut direct = Direct::new();
    let pointer = Pointer::plan(&room[0..1]);
    for target in [[5.0, 0.0], [7.0, 0.0]] {
        let done = drag(&rig, &mut direct, &pointer, [6.0, 0.0], target).unwrap();
        rig.execute(&done, &room[0..1]);
        assert_eq!(rig.wall_now(room[0]).end, target);
        // The wall that met the end never turns: it stays and the corner opens.
        assert_eq!(rig.wall_now(room[1]).start, [6.0, 0.0]);
        rig.undo();
        assert_eq!(rig.wall_now(room[1]).start, [6.0, 0.0]);
        assert!((floor_area(&rig) - before).abs() < 1e-9);
    }
}

#[test]
fn a_stem_on_the_dragged_wall_follows_its_new_line_and_a_disallowed_end_moves_alone() {
    let rig = Rig::new();
    let wall = rig.wall([0.0, 0.0], [10.0, 0.0]);
    let stem = rig.wall([4.0, 0.0], [4.0, 3.0]);
    rig.run(
        "archbuilder.wall.move_end",
        json!({"wall": wall.to_string(), "end": "end", "to": [10.0, 2.0]}),
    )
    .unwrap();
    // The line through (0,0) and (10,2) passes (4, 0.8): the stem's end slid up onto it.
    let end = rig.wall_now(stem).start;
    assert!(
        (end[0] - 4.0).abs() < 1e-9 && (end[1] - 0.8).abs() < 1e-9,
        "{end:?}"
    );
    rig.undo();
    let a = rig.wall([0.0, 5.0], [4.0, 5.0]);
    let b = rig.wall([4.0, 5.0], [4.0, 8.0]);
    rig.run(
        "archbuilder.wall.disallow_join",
        json!({"walls": [a.to_string()], "end": "end"}),
    )
    .unwrap();
    rig.run(
        "archbuilder.wall.move_end",
        json!({"wall": a.to_string(), "end": "end", "to": [3.0, 5.0]}),
    )
    .unwrap();
    assert_eq!(
        rig.wall_now(b).start,
        [4.0, 5.0],
        "a disallowed join moves alone"
    );
}

#[test]
fn a_refused_end_move_tells_the_range_after_the_move() {
    let rig = Rig::new();
    let wall = rig.wall([0.0, 0.0], [10.0, 0.0]);
    rig.run(
        "archbuilder.door.place",
        json!({"wall": wall, "distance": 1.0}),
    )
    .unwrap();
    let error = rig
        .run(
            "archbuilder.wall.move_end",
            json!({"wall": wall.to_string(), "end": "start", "to": [5.0, 0.0]}),
        )
        .unwrap_err();
    assert_eq!(error.code(), "ab.model.insert_outside");
    let to = error
        .arguments()
        .get("to")
        .map(|v| format!("{v:?}"))
        .unwrap_or_default();
    assert!(to.contains("5.0"), "{to}");
}

#[test]
fn the_value_box_echoes_the_reading_and_keeps_a_text_it_cannot_read() {
    let rig = Rig::new();
    let _w1 = rig.wall([0.0, 0.0], [6.0, 0.0]);
    let w2 = rig.wall([0.0, 4.0], [6.0, 4.0]);
    let mut direct = Direct::new();
    let pointer = Pointer::plan(&[w2]);
    let snapshot = rig.document.snapshot();
    let click = |at: [f64; 2]| Input {
        pixel: [at[0] * PPU, -at[1] * PPU],
        ..pointer.at(&rig, &snapshot, at, 0.0)
    };
    // The value stands a quarter of the way along the line from the other wall: (0.25 of 4 m) 1 m.
    assert!(direct.press(&click([3.1, 1.15])));
    assert!(direct.release(&click([3.1, 1.15])).is_none());
    let localizer = archbuilder::localizer(&["en-US".to_owned()]).unwrap();
    let shown = |direct: &Direct| {
        let (_, mut field) = direct.input().expect("the input is open");
        direct.explain(&mut field, &localizer);
        field
    };
    let typed = |direct: &mut Direct, text: &str| {
        direct.edited(&DynamicEvent::Edited {
            index: 0,
            text: text.into(),
        });
    };
    let field = shown(&direct);
    assert!(field.select_all);
    assert_eq!((field.unit.as_str(), field.note.as_str()), ("m", ""));
    assert!(field.text.chars().all(|c| !c.is_alphabetic()), "{field:?}");
    // Any length unit, arithmetic and a change, echoed before Enter.
    for text in ["4200 mm", "2 + 2.2", "+0.4 - 20 cm"] {
        typed(&mut direct, text);
        let note = shown(&direct).note;
        assert!(note.starts_with("= "), "{text}: {note}");
    }
    typed(&mut direct, "abc");
    assert!(direct.edited(&DynamicEvent::Enter { index: 0 }).is_none());
    let field = shown(&direct);
    assert!(field.warning && !field.note.is_empty(), "{field:?}");
    assert_eq!(field.text, "abc");
    typed(&mut direct, "5");
    assert!(!shown(&direct).warning);
}

#[test]
fn alt_turns_snapping_off_while_dragging() {
    let rig = Rig::new();
    let a = rig.wall([0.0, 0.0], [4.0, 0.0]);
    let _b = rig.wall([6.0, 0.0], [6.0, 3.0]);
    let mut direct = Direct::new();
    let pointer = Pointer::plan(&[a]);
    let snapshot = rig.document.snapshot();
    let at = |p: [f64; 2]| Input {
        free: true,
        ..pointer.at(&rig, &snapshot, p, 1.0)
    };
    assert!(direct.press(&at([4.0, 0.0])));
    assert!(direct.moved(&at([6.013, 0.007])));
    let done = direct.release(&at([6.013, 0.007])).unwrap();
    assert_eq!(done.commands[0].params["to"], json!([6.013, 0.007]));
}

#[test]
fn escape_in_the_dimension_input_closes_it_and_changes_nothing() {
    let rig = Rig::new();
    let _w1 = rig.wall([0.0, 0.0], [6.0, 0.0]);
    let w2 = rig.wall([0.0, 4.0], [6.0, 4.0]);
    let mut direct = Direct::new();
    let pointer = Pointer::plan(&[w2]);
    let snapshot = rig.document.snapshot();
    let click = |at: [f64; 2]| Input {
        pixel: [at[0] * PPU, -at[1] * PPU],
        ..pointer.at(&rig, &snapshot, at, 0.0)
    };
    assert!(direct.press(&click([3.1, 1.15])));
    assert!(direct.release(&click([3.1, 1.15])).is_none());
    let (_, field) = direct.input().unwrap();
    assert!(field.escape_cancels);
    assert!(direct.edited(&DynamicEvent::Cancel { index: 0 }).is_none());
    assert!(direct.input().is_none());
    assert_eq!(rig.wall_now(w2).start, [0.0, 4.0]);
}

#[test]
fn in_a_plan_view_a_drag_takes_the_wall_the_drawing_shows_not_the_one_above_it() {
    let rig = Rig::new();
    let ground = rig.wall([5.0, 0.0], [5.0, 6.0]);
    let snapshot = rig.document.snapshot();
    let upper_storey = archbuilder_model::spatial::storeys(
        &snapshot,
        archbuilder_model::spatial::buildings(&snapshot)[0].id,
    )[1]
    .storey
    .id;
    rig.run(
        "archbuilder.wall.create",
        json!({"start": [5.0, 0.0], "end": [5.0, 6.0], "height": 3.0,
               "storey": upper_storey.to_string()}),
    )
    .unwrap();
    let snapshot = rig.document.snapshot();
    let upper = rig
        .walls()
        .into_iter()
        .map(|(id, _)| id)
        .find(|id| *id != ground)
        .unwrap();
    let selection = [ground];
    let pointer = Pointer::plan(&selection);
    let input = pointer.at(&rig, &snapshot, [5.0, 3.0], 0.0);
    // Straight down, the view ray meets the upper wall first: the selected one below is not held.
    assert_eq!(archbuilder::direct::grabbed(&input), None);
    // A plan view of the ground storey picks from its drawing, which has only the ground wall.
    let drawn = [ground];
    let in_plan = Input {
        side: None,
        plan: Some(&drawn),
        ..pointer.at(&rig, &snapshot, [5.0, 3.0], 0.0)
    };
    assert_eq!(archbuilder::direct::grabbed(&in_plan), Some(ground));
    let mut direct = Direct::new();
    assert!(direct.press(&in_plan));
    let to = Input {
        side: None,
        plan: Some(&drawn),
        ..pointer.at(&rig, &snapshot, [5.6, 3.0], 0.0)
    };
    direct.moved(&to);
    let done = direct.release(&to).unwrap();
    rig.execute(&done, &[ground]);
    // The ground wall moved (to the snap step near the pointer), the upper one stayed.
    assert!(
        rig.wall_now(ground).start[0] > 5.3,
        "{:?}",
        rig.wall_now(ground)
    );
    assert!((rig.wall_now(upper).start[0] - 5.0).abs() < 1e-9);
}

#[test]
fn the_handles_of_a_ramp_and_of_a_railing_by_path_move_what_they_belong_to() {
    use archbuilder::direct::{HandleKind, handles};
    let rig = Rig::new();
    let made = rig
        .run(
            "archbuilder.ramp.create",
            json!({"start": [1.0, 1.0], "to": [7.0, 1.0], "rise": 1.0, "landing_start": 1.0,
                   "railings": ["left"]}),
        )
        .unwrap();
    let ramp: ObjectId = made.value["ramp"].as_str().unwrap().parse().unwrap();
    let hosted: ObjectId = made.value["railings"][0].as_str().unwrap().parse().unwrap();
    let ramp_now = |rig: &Rig| {
        archbuilder_model::ramp::Ramp::from_values(
            &spatial::get(&rig.document.snapshot(), ramp).unwrap().values,
        )
        .unwrap()
    };
    // The foot, the end of the first run (the run starts after the 1 m landing) and the width.
    let shown = handles(&rig.document.snapshot(), &[ramp], &plan());
    let at_of = |f: &dyn Fn(&HandleKind) -> bool| {
        shown
            .iter()
            .find(|h| f(&h.kind))
            .map(|h| (h.at[0], h.at[1]))
            .unwrap()
    };
    assert_eq!(
        at_of(&|k| matches!(k, HandleKind::RampStart(_))),
        (1.0, 1.0)
    );
    assert_eq!(at_of(&|k| matches!(k, HandleKind::RampEnd(_))), (8.0, 1.0));
    let width = at_of(&|k| matches!(k, HandleKind::RampWidth(_)));
    assert!((width.0 - 5.0).abs() < 1.0e-9 && (width.1 - 1.6).abs() < 1.0e-9);
    // A railing on a ramp follows it and has no handle.
    assert!(handles(&rig.document.snapshot(), &[hosted], &plan()).is_empty());
    // Dragging the end handle from (8, 1) to (2, 5) turns the run north (it starts at (2, 1)) and
    // shortens it to 4 m.
    let mut direct = Direct::new();
    let pointer = Pointer::plan(&[ramp]);
    let done = drag(&rig, &mut direct, &pointer, [8.0, 1.0], [2.0, 5.0]).unwrap();
    assert_eq!(done.commands[0].name, "archbuilder.ramp.move_end");
    rig.execute(&done, &[ramp]);
    let r = ramp_now(&rig);
    assert_eq!(r.start, [1.0, 1.0]);
    assert!(
        (r.length - 4.0).abs() < 1.0e-9
            && (r.direction - std::f64::consts::FRAC_PI_2).abs() < 1.0e-9
    );
    rig.undo();
    assert!((ramp_now(&rig).length - 6.0).abs() < 1.0e-9);
    // The foot handle: the end of the run stays at (8, 1); the foot goes to (1, 3).
    let done = drag(&rig, &mut direct, &pointer, [1.0, 1.0], [1.0, 3.0]).unwrap();
    rig.execute(&done, &[ramp]);
    assert_eq!(ramp_now(&rig).start, [1.0, 3.0]);
    rig.undo();
    // The width handle: 0.5 m across the run line makes the ramp 1 m wide; the command is a
    // property change, one undo step.
    let done = drag(&rig, &mut direct, &pointer, [5.0, 1.6], [5.0, 1.5]).unwrap();
    assert_eq!(done.commands[0].name, "archbuilder.property.set");
    rig.execute(&done, &[ramp]);
    assert!((ramp_now(&rig).width - 1.0).abs() < 1.0e-9);
    rig.undo();
    assert!((ramp_now(&rig).width - 1.2).abs() < 1.0e-9);
    // A railing by path has a handle at every point; a point is moved in plan.
    let rail: ObjectId = rig
        .run(
            "archbuilder.railing.create",
            json!({"points": [[0.0, 8.0], [4.0, 8.0], [4.0, 11.0]]}),
        )
        .unwrap()
        .value["railing"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();
    let points = handles(&rig.document.snapshot(), &[rail], &plan())
        .iter()
        .filter(|h| matches!(h.kind, HandleKind::RailingPoint { .. }))
        .count();
    assert_eq!(points, 3);
    let pointer = Pointer::plan(&[rail]);
    let done = drag(&rig, &mut direct, &pointer, [4.0, 8.0], [6.0, 8.0]).unwrap();
    assert_eq!(done.commands[0].name, "archbuilder.railing.move_point");
    rig.execute(&done, &[rail]);
    let path_now = |rig: &Rig| {
        archbuilder_model::railing::Railing::from_values(
            &spatial::get(&rig.document.snapshot(), rail).unwrap().values,
        )
        .unwrap()
        .path
    };
    assert_eq!(path_now(&rig)[1].point[..2], [6.0, 8.0]);
    rig.undo();
    assert_eq!(path_now(&rig)[1].point[..2], [4.0, 8.0]);
    // A point dropped on its neighbor makes nothing.
    let nothing = drag(&rig, &mut direct, &pointer, [4.0, 8.0], [0.0, 8.0]);
    assert!(nothing.is_none());
    // A selected ramp is dragged whole like a stair.
    let done = drag(
        &rig,
        &mut direct,
        &Pointer::plan(&[ramp]),
        [5.0, 1.0],
        [5.0, 3.0],
    )
    .unwrap();
    assert_eq!(done.commands[0].name, "archbuilder.modify.move");
}

#[test]
fn a_door_dragged_into_another_wall_changes_its_host() {
    let rig = Rig::new();
    let first = rig.wall([0.0, 0.0], [6.0, 0.0]);
    let second = rig.wall([0.0, 3.0], [6.0, 3.0]);
    rig.run(
        "archbuilder.door.place",
        json!({"wall": first, "distance": 2.0}),
    )
    .unwrap();
    let door = hosted(&rig.document.snapshot(), first)[0].0.id;
    let mut direct = Direct::new();
    let pointer = Pointer::plan(&[door]);
    let done = drag(&rig, &mut direct, &pointer, [2.0, 0.0], [4.0, 3.02]).unwrap();
    assert_eq!(done.commands[0].name, "archbuilder.insert.rehost");
    rig.execute(&done, &[door]);
    let snapshot = rig.document.snapshot();
    assert!(hosted(&snapshot, first).is_empty());
    assert!((hosted(&snapshot, second)[0].1.distance - 4.0).abs() < 1e-9);
    // Between the walls it still slides on its own.
    let done = drag(&rig, &mut direct, &pointer, [4.0, 3.0], [3.0, 2.0]).unwrap();
    assert_eq!(done.commands[0].name, "archbuilder.modify.move");
}

#[test]
fn the_corner_of_two_selected_walls_has_one_handle_that_turns_both() {
    let rig = Rig::new();
    let [a, b, c, _] = room_r(&rig);
    let selection = [a, b];
    let snapshot = rig.document.snapshot();
    let pointer = Pointer::plan(&selection);
    let mut direct = Direct::new();
    assert!(direct.press(&pointer.at(&rig, &snapshot, [5.0, 0.0], 0.0)));
    assert!(direct.moved(&pointer.at(&rig, &snapshot, [6.0, -0.5], 0.0)));
    let done = direct
        .release(&pointer.at(&rig, &snapshot, [6.0, -0.5], 0.0))
        .unwrap();
    rig.execute(&done, &selection);
    assert_eq!(ends(&rig, a), [[0.0, 0.0], [6.0, -0.5]]);
    assert_eq!(ends(&rig, b), [[6.0, -0.5], [5.0, 4.0]]);
    assert_eq!(ends(&rig, c), [[5.0, 4.0], [0.0, 4.0]]);
}

#[test]
fn a_curved_wall_shows_radius_angle_and_arc_length_and_takes_a_typed_radius() {
    let rig = Rig::new();
    let a = create(
        &rig,
        "archbuilder.wall.create",
        json!({"start": [0.0, 0.0], "end": [4.0, 0.0], "through": [2.0, -1.0]}),
        "wall",
    );
    let mut ui = Dimensions::of(&rig, a);
    let found: Vec<Measure> = ui.all().iter().map(|d| d.measure).collect();
    for wanted in [Measure::Radius, Measure::Angle, Measure::ArcLength] {
        assert!(found.contains(&wanted), "{found:?}");
    }
    let radius = ui.one(|m| m == Measure::Radius);
    let done = ui.enter(&radius, Some("5")).unwrap();
    rig.execute(&done, &[a]);
    let arc = rig.wall_now(a).arc().unwrap();
    assert!((arc.radius - 5.0).abs() < 1.0e-9, "{}", arc.radius);
}

#[test]
fn windows_and_levels_are_dragged_up_and_along_in_a_section() {
    let rig = Rig::new();
    let wall = rig.wall([0.0, 0.0], [6.0, 0.0]);
    let window = create(
        &rig,
        "archbuilder.window.place",
        json!({"wall": wall, "distance": 2.0, "sill": 0.9}),
        "insert",
    );
    let level = spatial::objects(&rig.document.snapshot(), archbuilder_model::types::LEVEL)[0].id;
    let drag = |id: ObjectId, from: [f64; 2], to: [f64; 2]| {
        let mut direct = Direct::new();
        let pointer = Pointer {
            frame: side(),
            selection: vec![id],
            ctrl: false,
        };
        let snapshot = rig.document.snapshot();
        let found = [id];
        let at = |p: [f64; 2]| Input {
            pixel: [p[0] * PPU, -p[1] * PPU],
            ray: None,
            free: true,
            side: Some(p[1]),
            plan: Some(&found),
            ..pointer.at(&rig, &snapshot, [p[0], 0.0], p[1])
        };
        assert!(direct.press(&at(from)));
        assert!(direct.moved(&at(to)));
        let done = direct.release(&at(to)).unwrap();
        assert_eq!(done.commands[0].name, "archbuilder.modify.move");
        rig.execute(&done, &[id]);
    };
    let now = || {
        let snapshot = rig.document.snapshot();
        Insert::of(&snapshot, &spatial::get(&snapshot, window).unwrap()).unwrap()
    };
    // To the right and up at once, on steps of five centimeters; one undo takes both back.
    drag(window, [2.0, 1.5], [3.0, 1.82]);
    assert!((now().distance - 3.0).abs() < 1e-9, "{:?}", now());
    assert!((now().sill - 1.2).abs() < 1e-9, "{:?}", now());
    rig.undo();
    assert!((now().distance - 2.0).abs() < 1e-9 && (now().sill - 0.9).abs() < 1e-9);
    // Nearly upright is upright.
    drag(window, [2.0, 1.5], [2.05, 1.8]);
    assert!((now().distance - 2.0).abs() < 1e-9, "{:?}", now());
    // The line of a level is no part of the drawing and is still taken.
    drag(level, [5.0, 0.0], [5.0, 0.31]);
    let snapshot = rig.document.snapshot();
    let level = spatial::get(&snapshot, level).unwrap();
    let up =
        archbuilder_model::types::meters(&level.values, archbuilder_model::types::level::ELEVATION);
    assert!((up.unwrap() - 0.3).abs() < 1e-9, "{up:?}");
    // A click on the line selects the storey that stands on the level: it takes the level along.
    let storey = spatial::objects(&snapshot, archbuilder_model::types::STOREY)[0].id;
    drag(storey, [5.0, 0.3], [5.0, 0.0]);
    let snapshot = rig.document.snapshot();
    let level = spatial::get(&snapshot, level.id).unwrap();
    let up =
        archbuilder_model::types::meters(&level.values, archbuilder_model::types::level::ELEVATION);
    assert!(up.unwrap().abs() < 1e-9, "{up:?}");
}
