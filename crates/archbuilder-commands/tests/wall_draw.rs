//! `archbuilder.wall.draw`: a shape of walls is the same walls drawn one by one, in one step.

#![allow(clippy::unwrap_used, reason = "test code")]

use std::sync::Arc;

use arc_command::{Invocation, Invoker, Outcome, Permission, Session, Surface};
use arc_doc::graph::Evaluators;
use arc_doc::{Document, DocumentConfig, Snapshot};
use archbuilder_model::room::{self, State};
use archbuilder_model::spatial;
use archbuilder_model::types;
use archbuilder_model::wall::{LocationLine, Wall};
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

#[test]
fn picked_floor_edges_give_joined_walls_inside_them_that_enclose_a_room() {
    let env = Env::new();
    env.run(
        "archbuilder.floor.create",
        json!({"points": [[0.0, 0.0], [6.0, 0.0], [6.0, 4.0], [0.0, 4.0]]}),
    )
    .unwrap();
    // One click beside each edge, on the inside.
    for at in [[3.0, 0.2], [5.8, 2.0], [3.0, 3.8], [0.2, 2.0]] {
        env.draw(
            json!({"shape": "pick_face", "points": [at], "thickness": 0.2,
                        "location_line": "center"}),
        )
        .unwrap();
    }
    let snapshot = env.document.snapshot();
    let storey = spatial::lowest_storey(&snapshot).unwrap();
    for wall in spatial::walls(&snapshot, storey.id) {
        let wall = Wall::from_values(&wall.values).unwrap();
        // The baseline is the exterior face, on the picked edge; the body is inside it.
        assert_eq!(wall.location, LocationLine::Exterior);
        for corner in wall.plain_footprint() {
            assert!(
                (-1.0e-9..=6.0 + 1.0e-9).contains(&corner[0])
                    && (-1.0e-9..=4.0 + 1.0e-9).contains(&corner[1]),
                "{corner:?}"
            );
        }
    }
    // 5.6 m by 3.6 m between the inner faces.
    assert!((env.room_at([3.0, 2.0]) - 20.16).abs() < 1.0e-6);
}

#[test]
fn a_picked_line_takes_the_position_line_and_offsets_toward_the_click() {
    let env = Env::new();
    // Nothing there to pick.
    let nothing = env.draw(json!({"shape": "pick_line", "points": [[1.0, 1.0]]}));
    assert!(nothing.is_err());
    env.draw(json!({"shape": "path", "points": [[0.0, 0.0], [5.0, 0.0]], "thickness": 0.2}))
        .unwrap();
    let made = env
        .draw(
            json!({"shape": "pick_line", "points": [[2.0, -0.25]], "offset": 1.0,
                     "location_line": "center", "thickness": 0.2}),
        )
        .unwrap()
        .value;
    let id = made["walls"][0].as_str().unwrap().parse().unwrap();
    let snapshot = env.document.snapshot();
    let wall = Wall::from_values(&spatial::get(&snapshot, id).unwrap().values).unwrap();
    // The click is below the axis: the new wall is 1 m below it, with the click's side inside.
    assert!((wall.start[1] + 1.0).abs() < 1.0e-9 && (wall.end[1] + 1.0).abs() < 1.0e-9);
    assert!(wall.start[0] < wall.end[0], "{wall:?}");
}

#[test]
fn a_picked_curved_face_gives_a_wall_on_the_same_center() {
    let env = Env::new();
    // A quarter circle of radius 5 about the origin, 0.2 thick: its outer face has radius 5.1.
    env.draw(json!({"shape": "arc_ends", "thickness": 0.2,
                    "points": [[5.0, 0.0], [0.0, 5.0], [3.5355339059327378, 3.5355339059327378]]}))
        .unwrap();
    let out = 5.15 * std::f64::consts::FRAC_1_SQRT_2;
    let made = env
        .draw(json!({"shape": "pick_face", "points": [[out, out]], "thickness": 0.2}))
        .unwrap()
        .value;
    let id = made["walls"][0].as_str().unwrap().parse().unwrap();
    let snapshot = env.document.snapshot();
    let wall = Wall::from_values(&spatial::get(&snapshot, id).unwrap().values).unwrap();
    let arc = wall.arc().unwrap();
    assert!(arc.center[0].abs() < 1.0e-9 && arc.center[1].abs() < 1.0e-9);
    assert!((arc.radius - 5.1).abs() < 1.0e-9, "{arc:?}");
}

#[test]
fn a_fillet_cuts_two_walls_back_and_joins_them_with_an_arc_in_both_drawing_directions() {
    // The corner at (0, 0) of a wall along x and a wall along y, each drawn either way.
    for (first, other) in [
        ([[5.0, 0.0], [0.0, 0.0]], [[0.0, 0.0], [0.0, 5.0]]),
        ([[0.0, 0.0], [5.0, 0.0]], [[0.0, 5.0], [0.0, 0.0]]),
    ] {
        let env = Env::new();
        for wall in [first, other] {
            env.draw(json!({"shape": "path", "points": wall, "thickness": 0.2}))
                .unwrap();
        }
        let made = env
            .draw(json!({"shape": "fillet", "points": [[3.0, 0.0], [0.0, 3.0]], "radius": 2.0}))
            .unwrap()
            .value;
        let id = made["walls"][0].as_str().unwrap().parse().unwrap();
        let snapshot = env.document.snapshot();
        let arc = Wall::from_values(&spatial::get(&snapshot, id).unwrap().values).unwrap();
        let circle = arc.arc().unwrap();
        assert!((circle.radius - 2.0).abs() < 1.0e-9, "{circle:?}");
        assert!((circle.center[0] - 2.0).abs() < 1.0e-9 && (circle.center[1] - 2.0).abs() < 1.0e-9);
        assert!((circle.sweep.abs() - std::f64::consts::FRAC_PI_2).abs() < 1.0e-9);
        // The arc runs like the first wall and both walls stop where it starts.
        let storey = spatial::lowest_storey(&snapshot).unwrap();
        let mut ends: Vec<[f64; 2]> = Vec::new();
        for wall in spatial::walls(&snapshot, storey.id) {
            let wall = Wall::from_values(&wall.values).unwrap();
            ends.extend([wall.start, wall.end]);
        }
        for at in [[2.0, 0.0], [0.0, 2.0]] {
            let there = ends
                .iter()
                .filter(|p| (p[0] - at[0]).hypot(p[1] - at[1]) < 1.0e-9)
                .count();
            assert_eq!(there, 2, "{ends:?}");
        }
        assert!(env.document.undo().wait().unwrap().value);
        assert_eq!(env.walls().len(), 2);
    }
}

/// The arc walls of the lowest storey.
fn arcs(env: &Env) -> Vec<Wall> {
    let snapshot = env.document.snapshot();
    let storey = spatial::lowest_storey(&snapshot).unwrap();
    spatial::walls(&snapshot, storey.id)
        .iter()
        .filter_map(|w| Wall::from_values(&w.values))
        .filter(Wall::is_arc)
        .collect()
}

#[test]
fn rounding_a_corner_again_replaces_its_arc() {
    let env = Env::new();
    env.draw(json!({"shape": "path", "points": [[5.0, 0.0], [0.0, 0.0], [0.0, 5.0]]}))
        .unwrap();
    let corner = |radius: f64| {
        env.draw(json!({"shape": "fillet", "points": [[3.0, 0.0], [0.0, 3.0]], "radius": radius}))
    };
    let first = corner(1.0).unwrap().value;
    for radius in [1.0, 2.0] {
        let again = corner(radius).unwrap().value;
        assert_eq!(again["walls"], first["walls"]);
        assert_eq!(env.walls().len(), 3);
        let arc = arcs(&env)[0].arc().unwrap();
        assert!((arc.radius - radius).abs() < 1.0e-9, "{arc:?}");
    }
    assert_eq!(
        corner(-1.0).unwrap_err().code(),
        arc_command::error::codes::PARAMS_INVALID.code
    );
}

#[test]
fn rounding_again_with_the_walls_picked_the_other_way_replaces_the_arc() {
    let thin = ["exterior", "interior"];
    // A wall type whose core has unequal sides, on the lines of its core.
    let core = ["core_exterior", "core_center", "core_interior"];
    let cases = thin.iter().flat_map(|x| thin.map(|y| (None, *x, y))).chain(
        core.iter()
            .flat_map(|x| core.map(|y| (Some("Exterior masonry cavity"), *x, y))),
    );
    for (kind, x, y) in cases {
        for (toward_x, toward_y) in [(false, false), (false, true), (true, false), (true, true)] {
            let env = Env::new();
            for (end, line, toward) in [([5.0, 0.0], x, toward_x), ([0.0, 5.0], y, toward_y)] {
                let mut points = [[0.0, 0.0], end];
                if toward {
                    points.reverse();
                }
                let mut wall = json!({"shape": "path", "points": points, "location_line": line});
                match kind {
                    Some(name) => wall["type"] = json!(name),
                    None => wall["thickness"] = json!(0.2),
                }
                env.draw(wall).unwrap();
            }
            for points in [[[3.0, 0.0], [0.0, 3.0]], [[0.0, 3.0], [3.0, 0.0]]] {
                env.draw(json!({"shape": "fillet", "points": points, "radius": 2.0}))
                    .unwrap();
                let case = (x, y, toward_x, toward_y, points);
                assert_eq!(env.walls().len(), 3, "{case:?}");
                // Both faces of the arc meet a face of each wall at its two ends.
                let snapshot = env.document.snapshot();
                let storey = spatial::lowest_storey(&snapshot).unwrap();
                let (curved, straight): (Vec<Wall>, Vec<Wall>) =
                    spatial::walls(&snapshot, storey.id)
                        .iter()
                        .filter_map(|w| Wall::from_values(&w.values))
                        .partition(Wall::is_arc);
                let ends: Vec<[f64; 2]> = straight.iter().flat_map(Wall::plain_footprint).collect();
                for corner in curved[0].plain_footprint() {
                    assert!(
                        ends.iter()
                            .any(|p| (p[0] - corner[0]).hypot(p[1] - corner[1]) < 1.0e-9),
                        "{case:?}: {corner:?} of the arc, {ends:?}"
                    );
                }
            }
        }
    }
}

#[test]
fn walls_drawn_away_from_their_corner_stay_closed_around_the_arc() {
    for line in ["exterior", "interior"] {
        let env = Env::new();
        for end in [[5.0, 0.0], [0.0, 5.0]] {
            env.draw(json!({"shape": "path", "points": [[0.0, 0.0], end],
                "thickness": 0.2, "location_line": line}))
                .unwrap();
        }
        env.draw(json!({"shape": "fillet", "points": [[3.0, 0.0], [0.0, 3.0]], "radius": 2.0}))
            .unwrap();
        let arc = arcs(&env)[0];
        let snapshot = env.document.snapshot();
        let storey = spatial::lowest_storey(&snapshot).unwrap();
        let ends: Vec<[f64; 2]> = spatial::walls(&snapshot, storey.id)
            .iter()
            .filter_map(|w| Wall::from_values(&w.values))
            .filter(|w| !w.is_arc())
            .flat_map(|w| w.plain_footprint())
            .collect();
        // Both faces of the arc meet a face of each wall at its two ends.
        for corner in arc.plain_footprint() {
            assert!(
                ends.iter()
                    .any(|p| (p[0] - corner[0]).hypot(p[1] - corner[1]) < 1.0e-9),
                "{line}: {corner:?} of the arc, {ends:?}"
            );
        }
    }
}

#[test]
fn a_rounded_corner_copies_the_top_and_keeps_hidden_and_pinned_walls() {
    let env = Env::new();
    env.draw(json!({"shape": "path", "points": [[5.0, 0.0], [0.0, 0.0], [0.0, 5.0]]}))
        .unwrap();
    let snapshot = env.document.snapshot();
    let storey = spatial::lowest_storey(&snapshot).unwrap();
    let walls: Vec<String> = spatial::walls(&snapshot, storey.id)
        .iter()
        .map(|w| w.id.to_string())
        .collect();
    env.run(
        "archbuilder.property.set",
        json!({"objects": walls, "field": "top_offset", "value": "0.4 m"}),
    )
    .unwrap();
    let fillet = json!({"shape": "fillet", "points": [[3.0, 0.0], [0.0, 3.0]]});
    let mut hidden = fillet.clone();
    hidden["except"] = json!(walls);
    assert_eq!(
        env.draw(hidden).unwrap_err().code(),
        archbuilder_commands::error::codes::NO_WALL_AT.code
    );
    env.run("archbuilder.element.pin", json!({"objects": walls}))
        .unwrap();
    assert_eq!(
        env.draw(fillet.clone()).unwrap_err().code(),
        archbuilder_model::error::codes::PINNED.code
    );
    env.run("archbuilder.element.unpin", json!({"objects": walls}))
        .unwrap();
    let made = env.draw(fillet).unwrap().value;
    let id = made["walls"][0].as_str().unwrap().parse().unwrap();
    let snapshot = env.document.snapshot();
    let arc = spatial::get(&snapshot, id).unwrap();
    assert!((archbuilder_model::wall::top_offset(&arc.values) - 0.4).abs() < 1.0e-9);
}
