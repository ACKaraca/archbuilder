//! `archbuilder.wall.draw`: a shape of walls is the same walls drawn one by one, in one step.

#![allow(clippy::unwrap_used, reason = "test code")]

use std::sync::Arc;

use arc_command::{Invocation, Invoker, Outcome, Permission, Session, Surface};
use arc_doc::graph::Evaluators;
use arc_doc::{Document, DocumentConfig, Snapshot};
use archbuilder_model::room::{self, State};
use archbuilder_model::spatial;
use archbuilder_model::types;
use serde_json::{Value as Json, json};

struct Env {
    document: Document,
    session: Session,
    registry: arc_command::Registry,
}

impl Env {
    fn new() -> Self {
        let config = DocumentConfig {
            workers: 0,
            ..DocumentConfig::default()
        };
        let document = Document::open(
            Snapshot::empty(Arc::new(archbuilder_commands::types().unwrap())),
            Arc::new(Evaluators::new()),
            config,
        )
        .unwrap();
        archbuilder_commands::install(&document);
        let env = Self {
            document,
            session: Session::new(Surface::Ui, [Permission::Read, Permission::Edit]),
            registry: archbuilder_commands::registry().unwrap(),
        };
        env.run("archbuilder.project.new", json!({})).unwrap();
        env
    }

    fn run(&self, command: &str, params: Json) -> arc_base::Result<Outcome> {
        let invocation = Invocation {
            seed: 7,
            ..Invocation::new(command, params)
        };
        Invoker::new(&self.registry).invoke(&self.document, &self.session, invocation)
    }

    fn draw(&self, params: Json) -> arc_base::Result<Outcome> {
        self.run("archbuilder.wall.draw", params)
    }

    /// Every wall without its identifier and name: its baseline and values.
    fn walls(&self) -> Vec<String> {
        let snapshot = self.document.snapshot();
        let storey = spatial::lowest_storey(&snapshot).unwrap();
        let mut walls: Vec<String> = spatial::walls(&snapshot, storey.id)
            .iter()
            .map(|w| {
                let mut values = w.values.clone();
                values[0] = None;
                format!("{values:?}")
            })
            .collect();
        walls.sort();
        walls
    }

    fn names(&self) -> Vec<String> {
        let snapshot = self.document.snapshot();
        let storey = spatial::lowest_storey(&snapshot).unwrap();
        let mut names: Vec<String> = spatial::walls(&snapshot, storey.id)
            .iter()
            .filter_map(|w| types::text(&w.values, types::wall::NAME).map(str::to_owned))
            .collect();
        names.sort();
        names.dedup();
        names
    }

    /// The area of the room placed at `at`, when it is enclosed.
    fn room_at(&self, at: [f64; 2]) -> f64 {
        self.run("archbuilder.room.place", json!({"points": [at]}))
            .unwrap();
        let snapshot = self.document.snapshot();
        let storey = spatial::lowest_storey(&snapshot).unwrap();
        let rooms = room::of_storey(&snapshot, storey.id);
        assert_eq!(rooms[0].state(), State::Enclosed);
        rooms[0].area().unwrap()
    }
}

#[test]
fn a23_a_rectangle_on_the_interior_face_has_the_clear_size_in_every_quadrant() {
    for corner in [[3.45, 4.2], [-3.45, 4.2], [-3.45, -4.2], [3.45, -4.2]] {
        let env = Env::new();
        env.draw(json!({"shape": "rectangle", "points": [[0.0, 0.0], corner],
                        "location_line": "interior"}))
            .unwrap();
        assert_eq!(env.walls().len(), 4);
        let area = env.room_at([corner[0] / 2.0, corner[1] / 2.0]);
        assert!((area - 3.45 * 4.2).abs() < 1.0e-6, "{corner:?} {area}");
    }
}

#[test]
fn a_shape_is_the_walls_drawn_one_by_one_and_one_undo_step() {
    let drawn = Env::new();
    drawn
        .draw(json!({"shape": "rectangle", "points": [[0.0, 0.0], [4.0, 3.0]]}))
        .unwrap();
    let single = Env::new();
    let corners = [[0.0, 0.0], [0.0, 3.0], [4.0, 3.0], [4.0, 0.0]];
    for k in 0..4 {
        single
            .run(
                "archbuilder.wall.create",
                json!({"start": corners[k], "end": corners[(k + 1) % 4]}),
            )
            .unwrap();
    }
    assert_eq!(drawn.walls(), single.walls());
    assert_eq!(drawn.names().len(), 4);
    drawn.document.undo().wait().unwrap();
    assert!(drawn.walls().is_empty());
}

#[test]
fn the_other_shapes_offset_radius_and_joining() {
    let env = Env::new();
    env.draw(
        json!({"shape": "circle", "points": [[0.0, 0.0], [3.0, 0.0]],
                    "location_line": "interior"}),
    )
    .unwrap();
    assert_eq!(env.walls().len(), 2);
    let area = env.room_at([0.0, 0.0]);
    assert!((area - std::f64::consts::PI * 9.0).abs() < 0.05, "{area}");

    let env = Env::new();
    env.draw(json!({"shape": "polygon", "sides": 8, "points": [[0.0, 0.0], [3.0, 0.0]]}))
        .unwrap();
    assert_eq!(env.walls().len(), 8);

    let env = Env::new();
    env.draw(
        json!({"shape": "rectangle", "points": [[0.0, 0.0], [4.0, 3.0]],
                    "offset": 0.5, "radius": 1.0, "location_line": "interior"}),
    )
    .unwrap();
    assert_eq!(env.walls().len(), 8);
    let area = env.room_at([2.0, 1.5]);
    let rounded = 5.0 * 4.0 - (4.0 - std::f64::consts::PI);
    assert!((area - rounded).abs() < 0.05, "{area}");

    let env = Env::new();
    env.draw(json!({"shape": "arc_center", "points": [[0.0, 0.0], [3.0, 0.0], [0.0, 5.0]]}))
        .unwrap();
    assert_eq!(env.walls().len(), 1);

    let env = Env::new();
    env.draw(json!({"shape": "rectangle", "points": [[0.0, 0.0], [4.0, 3.0]], "join": false}))
        .unwrap();
    let snapshot = env.document.snapshot();
    let storey = spatial::lowest_storey(&snapshot).unwrap();
    for wall in spatial::walls(&snapshot, storey.id) {
        let made = archbuilder_model::wall::Wall::of(&snapshot, &wall).unwrap();
        assert_eq!(
            made.start_join,
            archbuilder_model::wall::JoinStyle::Disallowed
        );
        assert_eq!(
            made.end_join,
            archbuilder_model::wall::JoinStyle::Disallowed
        );
    }

    let env = Env::new();
    let error = env
        .draw(json!({"shape": "rectangle", "points": [[0.0, 0.0], [4.0, 0.0]]}))
        .unwrap_err();
    assert_eq!(error.code(), "ab.cmd.wall_shape");
    assert!(env.walls().is_empty());
}

#[test]
fn a_path_and_the_two_point_arcs() {
    let env = Env::new();
    // Closed by coming back to the first point: a triangle read against its enclosed side.
    env.draw(
        json!({"shape": "path", "points": [[0.0, 0.0], [4.0, 0.0], [4.0, 3.0], [0.0, 0.0]],
                    "location_line": "interior"}),
    )
    .unwrap();
    assert_eq!(env.walls().len(), 3);
    let area = env.room_at([3.0, 1.0]);
    assert!((area - 6.0).abs() < 1.0e-6, "{area}");

    // Open: two straight walls and the arc that rounds their corner.
    let env = Env::new();
    env.draw(
        json!({"shape": "path", "points": [[0.0, 0.0], [4.0, 0.0], [4.0, 3.0]],
                    "radius": 1.0}),
    )
    .unwrap();
    assert_eq!(env.walls().len(), 3);

    // The arc from (0,0) to (4,0) through (2,1) has radius 2.5.
    let env = Env::new();
    env.draw(json!({"shape": "arc_ends", "points": [[0.0, 0.0], [4.0, 0.0], [2.0, 1.0]]}))
        .unwrap();
    let made =
        env.draw(json!({"shape": "arc_tangent", "points": [[-1.0, 8.0], [0.0, 8.0], [2.0, 10.0]]}));
    let leaves = &made.unwrap().value["leaves"];
    // The quarter arc leaves eastward and arrives northward.
    assert!((leaves[0][0].as_f64().unwrap() - 2.0).abs() < 1.0e-9);
    assert!((leaves[0][1].as_f64().unwrap() - 9.0).abs() < 1.0e-9);
    assert_eq!(env.walls().len(), 2);
}

#[test]
fn a_chosen_top_level_holds_the_walls() {
    let env = Env::new();
    let added = env
        .run("archbuilder.storey.add", json!({"elevation": 7.0}))
        .unwrap();
    let made = env
        .draw(
            json!({"shape": "rectangle", "points": [[0.0, 0.0], [4.0, 3.0]],
                     "top_level": added.value["level"]}),
        )
        .unwrap();
    assert!((made.value["height"].as_f64().unwrap() - 7.0).abs() < 1.0e-9);
}
