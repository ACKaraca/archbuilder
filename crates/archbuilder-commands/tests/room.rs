//! Rooms: placement by click point and in every region, derived areas, moving walls, deleting a
//! partition (redundant) and an outer wall (unenclosed), numbering, undo and save/reopen.

#![allow(clippy::unwrap_used, clippy::panic, reason = "test code")]

use std::sync::Arc;

use arc_base::ObjectId;
use arc_command::{Invocation, Invoker, Outcome, Permission, Session, Surface};
use arc_doc::graph::Evaluators;
use arc_doc::{Document, DocumentConfig, Snapshot};
use archbuilder_model::room::{self, Entry, State};
use archbuilder_model::spatial;
use archbuilder_model::types::STOREY;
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

    fn wall(&self, a: [f64; 2], b: [f64; 2]) -> ObjectId {
        let made = self
            .run("archbuilder.wall.create", json!({"start": a, "end": b}))
            .unwrap()
            .value;
        made["wall"].as_str().unwrap().parse().unwrap()
    }

    /// The 10 x 6 house of 0.2 m center-line walls; returns the outer walls.
    fn house(&self) -> Vec<ObjectId> {
        let c = [[0.0, 0.0], [0.0, 6.0], [10.0, 6.0], [10.0, 0.0]];
        (0..4).map(|k| self.wall(c[k], c[(k + 1) % 4])).collect()
    }

    fn rooms(&self) -> Vec<Entry> {
        let snapshot = self.document.snapshot();
        let storey = spatial::lowest_storey(&snapshot).unwrap();
        let mut rooms = room::of_storey(&snapshot, storey.id);
        // Identifiers are random; the numbers keep the order of placement.
        rooms.sort_by(|a, b| a.room.number.cmp(&b.room.number));
        rooms
    }

    fn undo(&self) {
        self.document.undo().wait().unwrap();
    }

    fn findings(&self) -> Vec<&'static str> {
        let snapshot = self.document.snapshot();
        let storey = spatial::objects(&snapshot, STOREY)[0].id;
        archbuilder_model::validate::room_findings(&snapshot, storey)
            .iter()
            .map(arc_base::Error::code)
            .collect()
    }
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-9
}

#[test]
fn clicks_in_both_rooms_of_the_house_give_the_hand_calculated_areas_and_numbers() {
    let env = Env::new();
    env.house();
    env.wall([5.0, 0.0], [5.0, 6.0]);
    env.run("archbuilder.room.place", json!({"points": [[2.5, 3.0]]}))
        .unwrap();
    env.run("archbuilder.room.place", json!({"points": [[7.5, 3.0]]}))
        .unwrap();
    let rooms = env.rooms();
    assert_eq!(rooms.len(), 2);
    for (room, number) in rooms.iter().zip(["101", "102"]) {
        assert_eq!(room.room.number.as_deref(), Some(number));
        assert_eq!(room.room.name, "Room");
        assert_eq!(room.state(), State::Enclosed);
        // 4.8 x 5.8 clear; 2 x (4.8 + 5.8); 3 m high by default.
        assert!(close(room.area().unwrap(), 27.84));
        assert!(close(room.perimeter().unwrap(), 21.2));
        assert!(close(room.volume().unwrap(), 27.84 * 3.0));
    }
    assert!(env.findings().is_empty());
    // A second room in an occupied region and a click outside are refused.
    assert!(
        env.run("archbuilder.room.place", json!({"points": [[3.0, 2.0]]}))
            .is_err()
    );
    assert!(
        env.run("archbuilder.room.place", json!({"points": [[30.0, 2.0]]}))
            .is_err()
    );
    assert_eq!(env.rooms().len(), 2);
}

#[test]
fn a_room_on_another_storey_is_numbered_in_the_hundred_of_its_storey() {
    let env = Env::new();
    env.house();
    env.run("archbuilder.room.place", json!({"points": [[5.0, 3.0]]}))
        .unwrap();
    let snapshot = env.document.snapshot();
    let lowest = spatial::lowest_storey(&snapshot).unwrap().id;
    let upper = spatial::objects(&snapshot, STOREY)
        .into_iter()
        .map(|s| s.id)
        .find(|id| *id != lowest)
        .unwrap();
    let c = [[0.0, 0.0], [0.0, 6.0], [10.0, 6.0], [10.0, 0.0]];
    for k in 0..4 {
        env.run(
            "archbuilder.wall.create",
            json!({"start": c[k], "end": c[(k + 1) % 4], "storey": upper.to_string()}),
        )
        .unwrap();
    }
    env.run(
        "archbuilder.room.place",
        json!({"storey": upper.to_string(), "points": [[5.0, 3.0]]}),
    )
    .unwrap();
    let snapshot = env.document.snapshot();
    let numbers: Vec<_> = room::of_storey(&snapshot, upper)
        .iter()
        .map(|r| r.room.number.clone())
        .collect();
    assert_eq!(numbers, vec![Some("201".to_owned())]);
}

#[test]
fn moving_the_partition_updates_both_areas() {
    let env = Env::new();
    env.house();
    let partition = env.wall([5.0, 0.0], [5.0, 6.0]);
    env.run("archbuilder.room.place_all", json!({})).unwrap();
    env.run(
        "archbuilder.modify.move",
        json!({"objects": [partition.to_string()], "displacement": [1.0, 0.0]}),
    )
    .unwrap();
    let areas: Vec<f64> = env.rooms().iter().map(|r| r.area().unwrap()).collect();
    // Clear widths 5.8 and 3.8 by 5.8.
    assert!(
        close(areas[0], 5.8 * 5.8) && close(areas[1], 3.8 * 5.8),
        "{areas:?}"
    );
}

#[test]
fn deleting_the_partition_makes_the_rooms_redundant_and_undo_restores_them() {
    let env = Env::new();
    env.house();
    let partition = env.wall([5.0, 0.0], [5.0, 6.0]);
    env.run("archbuilder.room.place_all", json!({})).unwrap();
    env.run(
        "archbuilder.wall.delete",
        json!({"walls": [partition.to_string()]}),
    )
    .unwrap();
    // The first placed (101) keeps its area; only 102 is redundant.
    let states: Vec<State> = env.rooms().iter().map(Entry::state).collect();
    assert_eq!(states, [State::Enclosed, State::Redundant]);
    assert!(env.rooms()[0].area().is_some() && env.rooms()[1].area().is_none());
    assert_eq!(env.findings(), ["ab.model.room_redundant"]);
    env.undo();
    assert!(env.rooms().iter().all(|r| r.state() == State::Enclosed));
}

#[test]
fn deleting_an_outer_wall_leaves_an_unenclosed_room_with_a_warning() {
    let env = Env::new();
    let walls = env.house();
    env.run("archbuilder.room.place", json!({"points": [[5.0, 3.0]]}))
        .unwrap();
    env.run(
        "archbuilder.wall.delete",
        json!({"walls": [walls[2].to_string()]}),
    )
    .unwrap();
    let rooms = env.rooms();
    assert_eq!(rooms[0].state(), State::Unenclosed);
    assert_eq!(rooms[0].area(), None);
    assert_eq!(env.findings(), ["ab.model.room_unenclosed"]);
    env.undo();
    assert_eq!(env.rooms()[0].state(), State::Enclosed);
}

#[test]
fn rooms_go_to_the_storey_of_the_plan_that_is_shown() {
    let env = Env::new();
    let snapshot = env.document.snapshot();
    let view = spatial::objects(&snapshot, archbuilder_model::types::PLAN_VIEW)
        .into_iter()
        .find(|v| {
            let storey = spatial::get(&snapshot, v.header.owner.unwrap()).unwrap();
            (spatial::storey_elevation(&snapshot, &storey) - 3.0).abs() < 1e-9
        })
        .unwrap();
    env.session
        .set_setting(
            archbuilder_commands::annotation::VIEW_SETTING,
            json!(view.id.to_string()),
        )
        .unwrap();
    env.house();
    env.run("archbuilder.room.place_all", json!({})).unwrap();
    assert!(env.rooms().is_empty());
    let snapshot = env.document.snapshot();
    assert_eq!(
        room::of_storey(&snapshot, view.header.owner.unwrap()).len(),
        1
    );
}

#[test]
fn place_all_places_exactly_the_missing_rooms_and_a_duplicate_number_is_a_warning() {
    let env = Env::new();
    env.house();
    env.wall([4.0, 0.0], [4.0, 6.0]);
    env.wall([7.0, 0.0], [7.0, 6.0]);
    env.run("archbuilder.room.place", json!({"points": [[2.0, 3.0]]}))
        .unwrap();
    let placed = env
        .run("archbuilder.room.place_all", json!({}))
        .unwrap()
        .value;
    assert_eq!(placed["rooms"].as_array().unwrap().len(), 2);
    assert_eq!(env.rooms().len(), 3);
    let numbers: Vec<_> = env
        .rooms()
        .iter()
        .map(|r| r.room.number.clone().unwrap())
        .collect();
    assert_eq!(numbers, ["101", "102", "103"]);
    // Nothing is missing now.
    assert!(env.run("archbuilder.room.place_all", json!({})).is_err());
    // The number of a room is set to another's: reported, not refused.
    let second = env.rooms()[1].id;
    env.run(
        "archbuilder.property.set",
        json!({"objects": [second.to_string()], "field": "number", "value": "101"}),
    )
    .unwrap();
    assert_eq!(
        env.findings(),
        [
            "ab.model.room_number_duplicate",
            "ab.model.room_number_duplicate"
        ]
    );
}

#[test]
fn rooms_move_and_are_deleted_with_undo() {
    let env = Env::new();
    env.house();
    env.run("archbuilder.room.place", json!({"points": [[5.0, 3.0]]}))
        .unwrap();
    let id = env.rooms()[0].id;
    env.run(
        "archbuilder.modify.move",
        json!({"objects": [id.to_string()], "displacement": [1.0, 1.0]}),
    )
    .unwrap();
    assert_eq!(env.rooms()[0].room.point, [6.0, 4.0]);
    let invocation = Invocation {
        seed: 7,
        selection: vec![id],
        ..Invocation::new("archbuilder.object.delete", json!({}))
    };
    Invoker::new(&env.registry)
        .invoke(&env.document, &env.session, invocation)
        .unwrap();
    assert!(env.rooms().is_empty());
    env.undo();
    assert_eq!(env.rooms().len(), 1);
}

#[test]
fn a_partition_that_runs_past_the_outer_walls_still_makes_two_rooms() {
    let env = Env::new();
    // A 12 x 5 box; the partition at x = 6 runs from y = -0.5 to y = 5.5.
    let c = [[0.0, 0.0], [12.0, 0.0], [12.0, 5.0], [0.0, 5.0]];
    for k in 0..4 {
        env.wall(c[k], c[(k + 1) % 4]);
    }
    env.wall([6.0, -0.5], [6.0, 5.5]);
    env.run("archbuilder.room.place_all", json!({})).unwrap();
    let rooms = env.rooms();
    assert_eq!(rooms.len(), 2);
    // 5.8 x 4.8 clear each.
    for room in &rooms {
        assert_eq!(room.state(), State::Enclosed);
        assert!(close(room.area().unwrap(), 5.8 * 4.8));
    }
    assert!(env.findings().is_empty());
}

#[test]
fn a_grid_of_long_crossing_walls_makes_four_rooms_and_floors_by_click_agree() {
    let env = Env::new();
    // Three horizontal and three vertical lines at 0, 4 and 8, each 1 m longer at both ends:
    // 2 x 2 cells of 3.8 x 3.8 clear.
    for v in [0.0, 4.0, 8.0] {
        env.wall([-1.0, v], [9.0, v]);
        env.wall([v, -1.0], [v, 9.0]);
    }
    env.run("archbuilder.room.place_all", json!({})).unwrap();
    let rooms = env.rooms();
    assert_eq!(rooms.len(), 4);
    for room in &rooms {
        assert_eq!(room.state(), State::Enclosed);
        assert!(close(room.area().unwrap(), 3.8 * 3.8));
        assert!(close(room.perimeter().unwrap(), 4.0 * 3.8));
    }
    let points: Vec<[f64; 2]> = rooms.iter().map(|r| r.room.point).collect();
    assert!(
        points
            .iter()
            .all(|p| (p[0] - 2.0).abs() < 1e-9 || (p[0] - 6.0).abs() < 1e-9)
    );
    assert!(env.findings().is_empty());
    // Nothing is missing, and a click in a cell with a room is refused.
    assert!(env.run("archbuilder.room.place_all", json!({})).is_err());
    assert!(
        env.run("archbuilder.room.place", json!({"points": [[2.5, 1.5]]}))
            .is_err()
    );
    // A floor by a click inside a cell is that cell.
    let made = env
        .run("archbuilder.floor.create", json!({"picks": [[6.0, 6.0]]}))
        .unwrap()
        .value;
    assert!(close(made["area"].as_f64().unwrap(), 3.8 * 3.8));
}

#[test]
fn place_all_puts_an_l_shaped_room_well_inside_it() {
    let env = Env::new();
    let l = [
        [0.0, 0.0],
        [10.0, 0.0],
        [10.0, 4.0],
        [4.0, 4.0],
        [4.0, 10.0],
        [0.0, 10.0],
    ];
    for k in 0..6 {
        env.wall(l[k], l[(k + 1) % 6]);
    }
    env.run("archbuilder.room.place_all", json!({})).unwrap();
    let rooms = env.rooms();
    assert_eq!(rooms.len(), 1);
    let (polygon, at) = (&rooms[0].footprint.polygon, rooms[0].room.point);
    // The distance to the nearest edge of the interior boundary.
    let depth = |p: [f64; 2]| {
        (0..polygon.len())
            .map(|k| {
                let (a, b) = (polygon[k], polygon[(k + 1) % polygon.len()]);
                let d = [b[0] - a[0], b[1] - a[1]];
                let t = (((p[0] - a[0]) * d[0] + (p[1] - a[1]) * d[1])
                    / (d[0] * d[0] + d[1] * d[1]))
                    .clamp(0.0, 1.0);
                (p[0] - a[0] - t * d[0]).hypot(p[1] - a[1] - t * d[1])
            })
            .fold(f64::MAX, f64::min)
    };
    // The arms are 3.8 m wide: the best a point can do is 1.9 m from the walls.
    assert!(depth(at) > 1.85, "{at:?} {}", depth(at));
}

/// The 12 x 12 box of center-line walls with a notch whose two ends land on the top wall, which
/// runs through as one piece.
fn notch_box(env: &Env) {
    env.wall([0.0, 0.0], [12.0, 0.0]);
    env.wall([12.0, 0.0], [12.0, 12.0]);
    env.wall([12.0, 12.0], [0.0, 12.0]);
    env.wall([0.0, 12.0], [0.0, 0.0]);
    env.wall([4.0, 12.0], [4.0, 8.0]);
    env.wall([4.0, 8.0], [8.0, 8.0]);
    env.wall([8.0, 8.0], [8.0, 12.0]);
}

#[test]
fn a_notch_ending_on_a_through_wall_gives_both_rooms_and_a_floor_of_the_main_area() {
    let env = Env::new();
    notch_box(&env);
    env.run("archbuilder.room.place_all", json!({})).unwrap();
    let mut areas: Vec<f64> = env.rooms().iter().map(|r| r.area().unwrap()).collect();
    areas.sort_by(f64::total_cmp);
    // Notch: 3.8 x 3.8 clear. Main: 11.8 x 11.8 less the notch's outer footprint 4.2 x 4.0.
    assert_eq!(areas.len(), 2);
    assert!(close(areas[0], 3.8 * 3.8), "{areas:?}");
    assert!(close(areas[1], 11.8 * 11.8 - 4.2 * 4.0), "{areas:?}");
    assert!(env.findings().is_empty());
    // A click in the main area makes a floor of the same area.
    env.run("archbuilder.floor.create", json!({"picks": [[2.0, 2.0]]}))
        .unwrap();
    let snapshot = env.document.snapshot();
    let floor = spatial::objects(&snapshot, archbuilder_model::types::FLOOR);
    let derived = archbuilder_model::floor::Derived::of(&snapshot, &floor[0]).unwrap();
    derived.boundary.check().unwrap();
    assert!(close(derived.area(), 11.8 * 11.8 - 4.2 * 4.0));
    // A hand-made chain still names each wall once.
    let walls = archbuilder_model::floor::storey_walls(
        &snapshot,
        spatial::lowest_storey(&snapshot).unwrap().id,
    );
    let id = walls[0].0;
    assert!(
        env.run(
            "archbuilder.floor.create",
            json!({"walls": [id, id, walls[1].0]})
        )
        .is_err()
    );
}

#[test]
fn a_partition_ending_on_one_wall_only_does_not_split_the_room() {
    let env = Env::new();
    env.house();
    env.wall([5.0, 0.0], [5.0, 3.0]);
    env.run("archbuilder.room.place_all", json!({})).unwrap();
    let rooms = env.rooms();
    assert_eq!(rooms.len(), 1);
    assert!(close(rooms[0].area().unwrap(), 9.8 * 5.8));
}

#[test]
fn a_plan_labels_each_room_of_its_storey_at_its_point_with_the_annotation_text_height() {
    let env = Env::new();
    env.house();
    env.wall([5.0, 0.0], [5.0, 6.0]);
    for x in [2.5, 7.5] {
        env.run("archbuilder.room.place", json!({"points": [[x, 3.0]]}))
            .unwrap();
    }
    let snapshot = env.document.snapshot();
    let view = spatial::objects(&snapshot, archbuilder_model::types::PLAN_VIEW)[0].id;
    let mut labels = archbuilder_model::room_labels::labels(&snapshot, view);
    labels.sort_by(|a, b| a.number.cmp(&b.number));
    assert_eq!(labels.len(), 2);
    let unit = spatial::unit_settings(&snapshot);
    let no_state = |_: State| String::new();
    for (label, (number, x)) in labels.iter().zip([("101", 2.5), ("102", 7.5)]) {
        assert_eq!(label.at, [x, 3.0]);
        // 2.5 mm of paper at 1:100.
        assert!(close(label.height, 0.25));
        assert_eq!(
            label.text(&unit, ',', &no_state),
            format!("Room  {number}\n27,84 m²")
        );
    }
    // Derived above, so the interface's lookup finds the same labels; a room is no plan view.
    let mut ready = archbuilder_model::room_labels::labels_ready(&snapshot, view).unwrap();
    ready.sort_by(|a, b| a.number.cmp(&b.number));
    assert_eq!(ready, labels);
    assert!(archbuilder_model::room_labels::labels(&snapshot, labels[0].room).is_empty());
}

/// A narrow room has its number below its name, a very small one goes without its area, and a name
/// that does not fit at the room's point goes elsewhere or on several lines.
#[test]
fn a_label_fits_into_its_room() {
    let env = Env::new();
    env.house();
    env.wall([1.6, 0.0], [1.6, 6.0]);
    env.wall([8.5, 0.0], [8.5, 6.0]);
    env.wall([8.5, 2.0], [10.0, 2.0]);
    for (x, y, name) in [(0.8, 3.0, "Laundry"), (9.2, 1.0, "WC"), (2.6, 3.0, "Hall")] {
        let params = json!({"points": [[x, y]], "name": name});
        env.run("archbuilder.room.place", params).unwrap();
    }
    let snapshot = env.document.snapshot();
    let view = spatial::objects(&snapshot, archbuilder_model::types::PLAN_VIEW)[0].id;
    let unit = spatial::unit_settings(&snapshot);
    let mut texts: Vec<_> = archbuilder_model::room_labels::labels(&snapshot, view)
        .iter()
        .map(|l| (l.at[0], l.text(&unit, '.', &|_| String::new())))
        .collect();
    texts.sort_by(|a, b| a.0.total_cmp(&b.0));
    let lines: Vec<Vec<&str>> = texts.iter().map(|t| t.1.lines().collect()).collect();
    assert_eq!(lines[0][..2], ["Laundry", "101"]);
    assert_eq!(lines[1][0], "Hall  103");
    assert_eq!(lines[2], ["WC", "102"]);

    let rooms = spatial::objects(&snapshot, archbuilder_model::types::ROOM);
    for (number, name) in [
        ("101", "Laundry and drying room"),
        ("103", "Multi-purpose hall of the ground floor"),
    ] {
        let has = |o: &&Arc<arc_doc::Object>| {
            archbuilder_model::types::text(&o.values, archbuilder_model::types::room::NUMBER)
                == Some(number)
        };
        let id = rooms.iter().find(has).unwrap().id;
        let params = json!({"object": id.to_string(), "name": name});
        env.run("archbuilder.object.rename", params).unwrap();
    }
    let labels = archbuilder_model::room_labels::labels(&env.document.snapshot(), view);
    let of = |number: &str| {
        let label = labels.iter().find(|l| l.number.as_deref() == Some(number));
        label.unwrap().name.clone()
    };
    assert_eq!(of("101"), "Laundry\nand\ndrying\nroom");
    assert_eq!(of("103"), "Multi-purpose hall of the ground floor");
}

#[test]
fn a_room_label_moves_off_a_dimension_chain_and_stays_in_its_room() {
    let env = Env::new();
    env.house();
    env.run("archbuilder.room.place", json!({"points": [[5.0, 3.0]]}))
        .unwrap();
    let snapshot = env.document.snapshot();
    let view = spatial::objects(&snapshot, archbuilder_model::types::PLAN_VIEW)[0].id;
    assert_eq!(
        archbuilder_model::room_labels::labels(&snapshot, view)[0].at,
        [5.0, 3.0]
    );
    // A chain whose line runs right through the room's point.
    env.run(
        "archbuilder.annotation.dimension",
        json!({"view": view, "offset": 0.0, "anchors": [
            {"role": "free", "at": [1.0, 3.0]}, {"role": "free", "at": [9.0, 3.0]}]}),
    )
    .unwrap();
    let snapshot = env.document.snapshot();
    let label = archbuilder_model::room_labels::labels(&snapshot, view).remove(0);
    assert_ne!(label.at, [5.0, 3.0]);
    // Still inside the room (interior 0.1..9.9 by 0.1..5.9) and the same on every derivation.
    assert!(label.at[0] > 0.1 && label.at[0] < 9.9 && label.at[1] > 0.1 && label.at[1] < 5.9);
    assert_eq!(
        archbuilder_model::room_labels::labels_ready(&snapshot, view).unwrap()[0].at,
        label.at
    );
    // Undo restores the original spot.
    env.undo();
    let snapshot = env.document.snapshot();
    assert_eq!(
        archbuilder_model::room_labels::labels(&snapshot, view)[0].at,
        [5.0, 3.0]
    );
}

/// The label of the one room of the document in its plan view.
fn label(env: &Env) -> archbuilder_model::room_labels::RoomLabel {
    let snapshot = env.document.snapshot();
    let view = spatial::objects(&snapshot, archbuilder_model::types::PLAN_VIEW)[0].id;
    let labels = archbuilder_model::room_labels::labels(&snapshot, view);
    assert_eq!(labels.len(), 1);
    labels[0].clone()
}

fn dump(env: &Env) -> String {
    let snapshot = env.document.snapshot();
    let mut lines: Vec<String> = snapshot
        .iter()
        .map(|(_, o)| format!("{} {:?} {:?}", o.id, o.header.owner, o.values))
        .collect();
    lines.sort();
    lines.join("\n")
}

#[test]
fn a_label_is_moved_and_put_back_and_the_room_stays_as_it_is() {
    let env = Env::new();
    let walls = env.house();
    env.run("archbuilder.room.place", json!({"points": [[5.0, 3.0]]}))
        .unwrap();
    let room = env.rooms()[0].clone();
    assert_eq!(label(&env).at, [5.0, 3.0]);
    assert!(!label(&env).placed);
    let before = dump(&env);
    // Put at (2, 1.5): the label is there, and the point and the area of the room are the same.
    let moved = env
        .run(
            "archbuilder.room.move_label",
            json!({"room": room.id, "to": [2.0, 1.5]}),
        )
        .unwrap()
        .value;
    assert_eq!(moved["at"], json!([2.0, 1.5]));
    assert_eq!(label(&env).at, [2.0, 1.5]);
    assert!(label(&env).placed);
    let after = env.rooms()[0].clone();
    assert_eq!(after.room.point, room.room.point);
    assert!(close(after.area().unwrap(), room.area().unwrap()));
    // A drag gives a displacement: from where the label is.
    env.run(
        "archbuilder.room.move_label",
        json!({"room": room.id, "displacement": [1.0, 1.0]}),
    )
    .unwrap();
    assert_eq!(label(&env).at, [3.0, 2.5]);
    assert!(label(&env).leader.is_none());
    // Farther from the room than the storey is wide is refused, and nothing changes.
    let far = env
        .run(
            "archbuilder.room.move_label",
            json!({"room": room.id, "to": [40.0, 3.0]}),
        )
        .unwrap_err();
    assert_eq!(far.code(), "ab.cmd.room_label_far");
    assert_eq!(label(&env).at, [3.0, 2.5]);
    // The wall on the left moves in past the label: the label stays where it was put, now
    // outside its room, with a leader to the nearest point of the room. When the wall moves
    // back it is inside again and has none.
    env.run(
        "archbuilder.modify.move",
        json!({"objects": [walls[0]], "displacement": [4.0, 0.0]}),
    )
    .unwrap();
    let outside = label(&env);
    assert!(outside.placed);
    assert_eq!(outside.at, [3.0, 2.5]);
    let (from, to) = outside.leader.unwrap();
    // The inner face of the moved wall is at x 4.1; the leader runs level to it from the edge
    // of the text.
    assert!(close(to[0], 4.1) && close(to[1], 2.5), "{to:?}");
    assert!(
        from[0] > 3.0 && from[0] < 4.1 && close(from[1], 2.5),
        "{from:?}"
    );
    env.undo();
    assert_eq!(label(&env).at, [3.0, 2.5]);
    assert!(label(&env).leader.is_none());
    // Back to the automatic place in one step; each step undoes to the document before it.
    let automatic = env
        .run(
            "archbuilder.room.move_label",
            json!({"room": room.id, "automatic": true}),
        )
        .unwrap()
        .value;
    assert!(automatic.get("at").is_none());
    assert_eq!(label(&env).at, [5.0, 3.0]);
    for _ in 0..3 {
        env.undo();
    }
    assert_eq!(dump(&env), before);
    // A pin holds the room, not where its label stands.
    env.run("archbuilder.element.pin", json!({"objects": [room.id]}))
        .unwrap();
    env.run(
        "archbuilder.room.move_label",
        json!({"room": room.id, "to": [8.0, 4.0]}),
    )
    .unwrap();
    assert_eq!(label(&env).at, [8.0, 4.0]);
    // One of the three ways at a time.
    let both = env.run(
        "archbuilder.room.move_label",
        json!({"room": room.id, "to": [2.0, 2.0], "automatic": true}),
    );
    assert_eq!(both.unwrap_err().code(), "cmd.params.invalid");
}

#[test]
fn a_label_beside_a_small_room_has_a_leader_and_counts_for_nothing_of_the_room_it_stands_in() {
    let env = Env::new();
    env.house();
    // A closet of 1 m by 1 m in the corner of the house, and the hall around it.
    env.wall([1.0, 0.0], [1.0, 1.0]);
    env.wall([0.0, 1.0], [1.0, 1.0]);
    env.run(
        "archbuilder.room.place",
        json!({"points": [[0.5, 0.5], [5.0, 3.0]]}),
    )
    .unwrap();
    let rooms = env.rooms();
    let (closet, hall) = (rooms[0].clone(), rooms[1].clone());
    assert!(closet.area().unwrap() < 1.0 && hall.area().unwrap() > 50.0);
    let before: Vec<f64> = rooms.iter().map(|r| r.area().unwrap()).collect();
    // The label of the closet is put into the hall, where its text has room.
    env.run(
        "archbuilder.room.move_label",
        json!({"room": closet.id, "to": [3.0, 2.0]}),
    )
    .unwrap();
    let snapshot = env.document.snapshot();
    let view = spatial::objects(&snapshot, archbuilder_model::types::PLAN_VIEW)[0].id;
    let labels = archbuilder_model::room_labels::labels(&snapshot, view);
    let of = |id| labels.iter().find(|l| l.room == id).unwrap();
    // It names the closet, with the area of the closet, and leads to the closet.
    let moved = of(closet.id);
    assert_eq!(moved.at, [3.0, 2.0]);
    assert_eq!(moved.name, closet.room.name);
    assert!(close(moved.area.unwrap(), closet.area().unwrap()));
    let (from, to) = moved.leader.unwrap();
    assert!(to[0] <= 1.0 && to[1] <= 1.0, "{to:?}");
    assert!(from[0] < 3.0 && from[1] < 2.0, "{from:?}");
    // The hall keeps its own label, its point and its area; so does the closet.
    let own = of(hall.id);
    assert!(own.leader.is_none());
    assert_eq!(own.name, hall.room.name);
    assert!(close(own.area.unwrap(), hall.area().unwrap()));
    let after: Vec<f64> = env.rooms().iter().map(|r| r.area().unwrap()).collect();
    assert_eq!(after, before);
    assert_eq!(env.rooms()[0].room.point, closet.room.point);
    assert!(env.findings().is_empty(), "{:?}", env.findings());
    // Back to the automatic place: no leader.
    env.run(
        "archbuilder.room.move_label",
        json!({"room": closet.id, "automatic": true}),
    )
    .unwrap();
    let snapshot = env.document.snapshot();
    let labels = archbuilder_model::room_labels::labels(&snapshot, view);
    assert!(labels.iter().all(|l| l.leader.is_none() && !l.placed));
}

#[test]
fn a_label_goes_with_its_room_when_the_room_is_moved_copied_mirrored_or_pasted() {
    let env = Env::new();
    let walls = env.house();
    env.run("archbuilder.room.place", json!({"points": [[5.0, 3.0]]}))
        .unwrap();
    let room = env.rooms()[0].id;
    env.run(
        "archbuilder.room.move_label",
        json!({"room": room, "to": [2.0, 1.5]}),
    )
    .unwrap();
    let mut all: Vec<Json> = walls.iter().map(|w| json!(w)).collect();
    all.push(json!(room));
    let placed = |env: &Env| -> Vec<[f64; 2]> {
        let mut out: Vec<[f64; 2]> = env.rooms().iter().filter_map(|e| e.room.label).collect();
        out.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
        out
    };
    env.run(
        "archbuilder.modify.move",
        json!({"objects": all, "displacement": [20.0, 0.0]}),
    )
    .unwrap();
    assert_eq!(placed(&env), [[22.0, 1.5]]);
    assert_eq!(label(&env).at, [22.0, 1.5]);
    env.undo();
    env.run(
        "archbuilder.modify.copy",
        json!({"objects": all, "displacement": [20.0, 0.0]}),
    )
    .unwrap();
    assert_eq!(placed(&env), [[2.0, 1.5], [22.0, 1.5]]);
    env.undo();
    env.run(
        "archbuilder.modify.mirror",
        json!({"objects": all, "axis": [[15.0, 0.0], [15.0, 1.0]], "keep": false}),
    )
    .unwrap();
    assert_eq!(placed(&env), [[28.0, 1.5]]);
    assert!(label(&env).placed);
    env.undo();
    env.run(
        "archbuilder.clipboard.paste",
        json!({"objects": all, "displacement": [0.0, 20.0]}),
    )
    .unwrap();
    assert_eq!(placed(&env), [[2.0, 1.5], [2.0, 21.5]]);
    env.undo();
    // Turned a quarter about the origin, the label turns with the room.
    env.run(
        "archbuilder.modify.rotate",
        json!({"objects": all, "base": [0.0, 0.0], "angle": "90 deg"}),
    )
    .unwrap();
    let turned = placed(&env);
    assert!(
        close(turned[0][0], -1.5) && close(turned[0][1], 2.0),
        "{turned:?}"
    );
    assert!(label(&env).placed);
    env.undo();
    // An instance of a group made of the room and its walls has the label where the room has it.
    let group = env
        .run("archbuilder.group.create", json!({"ids": all}))
        .unwrap()
        .value;
    let storey = spatial::lowest_storey(&env.document.snapshot()).unwrap().id;
    env.run(
        "archbuilder.group.place",
        json!({"group": group["group"], "storey": storey, "origin": [0.0, 40.0]}),
    )
    .unwrap();
    let both = placed(&env);
    assert_eq!(both.len(), 2, "{both:?}");
    assert!(close(both[1][0] - both[0][0], 0.0), "{both:?}");
}

#[test]
fn a_room_offset_in_an_instance_takes_its_label_along_and_a_crop_that_shows_a_room_names_it() {
    let env = Env::new();
    let walls = env.house();
    env.run("archbuilder.room.place", json!({"points": [[5.0, 3.0]]}))
        .unwrap();
    let room = env.rooms()[0].id;
    env.run(
        "archbuilder.room.move_label",
        json!({"room": room, "to": [2.0, 1.5]}),
    )
    .unwrap();
    // A crop around the right half of the room: the room's point is in it, the place of the
    // label is not. The view shows the room, so it names it, at the automatic place.
    let snapshot = env.document.snapshot();
    let view = spatial::objects(&snapshot, archbuilder_model::types::PLAN_VIEW)[0].id;
    env.run(
        "archbuilder.view.set_crop",
        json!({"view": view, "from": [4.0, -1.0], "to": [11.0, 7.0]}),
    )
    .unwrap();
    let cropped = label(&env);
    assert_eq!(cropped.at, [5.0, 3.0]);
    assert!(!cropped.placed);
    env.undo();
    assert_eq!(label(&env).at, [2.0, 1.5]);
    // A group of the house and its room, placed 20 m to the right; the room of the instance is
    // offset by (1, 1), and its label goes with it.
    let mut all: Vec<Json> = walls.iter().map(|w| json!(w)).collect();
    all.push(json!(room));
    let group = env
        .run(
            "archbuilder.group.create",
            json!({"ids": all, "origin": [0.0, 0.0]}),
        )
        .unwrap()
        .value;
    let storey = spatial::lowest_storey(&env.document.snapshot()).unwrap().id;
    let instance = env
        .run(
            "archbuilder.group.place",
            json!({"group": group["group"], "storey": storey, "origin": [20.0, 0.0]}),
        )
        .unwrap()
        .value["instance"]
        .clone();
    let placed = |env: &Env| -> Vec<[f64; 2]> {
        let mut out: Vec<[f64; 2]> = env.rooms().iter().filter_map(|e| e.room.label).collect();
        out.sort_by(|a, b| a[0].total_cmp(&b[0]));
        out
    };
    assert_eq!(placed(&env), [[2.0, 1.5], [22.0, 1.5]]);
    let generated = env
        .rooms()
        .iter()
        .find(|e| e.room.point[0] > 20.0)
        .unwrap()
        .id;
    env.run(
        "archbuilder.group.set_exception",
        json!({"instance": instance, "element": generated, "kind": "offset", "offset": [1.0, 1.0]}),
    )
    .unwrap();
    assert_eq!(placed(&env), [[2.0, 1.5], [23.0, 2.5]]);
    // Taken for the group, the label of the member is where it was: the offset is the
    // instance's own.
    env.run("archbuilder.group.edit", json!({"instance": instance}))
        .unwrap();
    assert_eq!(placed(&env), [[2.0, 1.5], [23.0, 2.5]]);
}

impl Env {
    fn arc(&self, a: [f64; 2], b: [f64; 2], bulge: f64) {
        self.run(
            "archbuilder.wall.create",
            json!({"start": a, "end": b, "bulge": bulge}),
        )
        .unwrap();
    }

    /// The only rooms of a click at each of `points` have `exact` areas, off by no more than the
    /// facets of the curved walls are, and the volume of the area under 3 m.
    fn curved_rooms(&self, points: &[[f64; 2]], exact: &[f64]) {
        for point in points {
            self.run("archbuilder.room.place", json!({"points": [point]}))
                .unwrap();
        }
        let rooms = self.rooms();
        assert_eq!(rooms.len(), exact.len());
        for (room, exact) in rooms.iter().zip(exact) {
            assert_eq!(room.state(), State::Enclosed);
            let area = room.area().unwrap();
            let within = archbuilder_model::wall::FACET_CHORD * room.perimeter().unwrap();
            assert!((area - exact).abs() < within, "{area} {exact}");
            assert!(close(room.volume().unwrap(), area * 3.0));
        }
        assert!(self.findings().is_empty());
    }
}

/// The area under a circle of radius `r` between `-a` and `a` from its center.
fn under_circle(r: f64, a: f64) -> f64 {
    a * (r * r - a * a).sqrt() + r * r * (a / r).asin()
}

#[test]
fn a_room_with_one_curved_side_is_enclosed() {
    let env = Env::new();
    env.wall([-3.0, 0.0], [3.0, 0.0]);
    env.arc([3.0, 0.0], [-3.0, 0.0], 1.0);
    // Half of a circle of radius 2.9, cut 0.1 from its center by the straight wall.
    let (r, h) = (2.9_f64, 0.1_f64);
    let exact = r * r * (h / r).acos() - h * (r * r - h * h).sqrt();
    env.curved_rooms(&[[0.0, 1.5]], &[exact]);
}

#[test]
fn a_round_room_of_two_arcs_is_enclosed() {
    let env = Env::new();
    env.arc([3.0, 0.0], [-3.0, 0.0], 1.0);
    env.arc([-3.0, 0.0], [3.0, 0.0], 1.0);
    env.curved_rooms(&[[0.0, 0.0]], &[std::f64::consts::PI * 2.9 * 2.9]);
}

#[test]
fn the_rooms_on_both_sides_of_a_curved_partition_are_enclosed() {
    let env = Env::new();
    env.house();
    // Chord 6 m, bulging 0.9 m toward the second room: radius 5.45 around (0.45, 3).
    env.arc([5.0, 0.0], [5.0, 6.0], 0.3);
    let left = 5.8 * (0.45 - 0.1) + under_circle(5.35, 2.9);
    let right = 5.8 * (9.9 - 0.45) - under_circle(5.55, 2.9);
    env.curved_rooms(&[[2.5, 3.0], [8.0, 3.0]], &[left, right]);
}

#[test]
fn a17_a_half_circle_wall_and_two_of_them_bound_rooms() {
    let env = Env::new();
    env.wall([0.0, 0.0], [4.0, 0.0]);
    env.wall([4.0, 0.0], [4.0, 3.0]);
    env.wall([0.0, 3.0], [0.0, 0.0]);
    // Counterclockwise from (4,3) to (0,3): the arc bulges away from the room.
    env.arc([4.0, 3.0], [0.0, 3.0], 1.0);
    env.run("archbuilder.room.place", json!({"points": [[2.0, 2.0]]}))
        .unwrap();
    let room = &env.rooms()[0];
    assert!((room.area().unwrap() - 16.69).abs() < 0.02);
    assert!((room.footprint.gross_area().unwrap() - 18.28).abs() < 0.02);
}

// Issue 122, the cases left after the correction for curved walls.

impl Env {
    /// A wall of `thickness`, straight or with `bulge`.
    fn thick(&self, a: [f64; 2], b: [f64; 2], thickness: f64, bulge: f64) {
        self.run(
            "archbuilder.wall.create",
            json!({"start": a, "end": b, "thickness": thickness, "bulge": bulge}),
        )
        .unwrap();
    }
}

/// The bulge of a quarter circle that turns to the left.
const QUARTER: f64 = 0.414_213_562_373_095_03;

#[test]
fn a_rounded_corner_between_walls_of_two_thicknesses_encloses_its_room() {
    // A room of 6 by 4 m by the center lines of its walls, 0.2 and 0.4 m thick in turn, with
    // the corner at (6, 0) rounded with a radius of 1 m.
    let room = |arc: f64| {
        let env = Env::new();
        env.thick([0.0, 0.0], [5.0, 0.0], 0.2, 0.0);
        env.thick([5.0, 0.0], [6.0, 1.0], arc, QUARTER);
        env.thick([6.0, 1.0], [6.0, 4.0], 0.4, 0.0);
        env.thick([6.0, 4.0], [0.0, 4.0], 0.2, 0.0);
        env.thick([0.0, 4.0], [0.0, 0.0], 0.4, 0.0);
        env
    };
    // Between the inner faces the room is 5.6 by 3.8 m. In the corner, the square of 0.8 by
    // 0.9 m from the center of the arc gives way to what lies inside the inner face of the arc.
    let square = 5.6 * 3.8 - 0.8 * 0.9;
    let quarter = |r: f64| std::f64::consts::PI * r * r / 4.0;
    // The arc as thick as the wall it leaves, 0.2 m: its inner face has the radius 0.9 and ends
    // 0.1 m before the face of the thicker wall, with a step.
    room(0.2).curved_rooms(&[[3.0, 2.0]], &[square + quarter(0.9)]);
    // The arc as thick as the wall it arrives at, 0.4 m: radius 0.8, and the step is at its
    // start, 0.1 m up from the face of the thinner wall.
    room(0.4).curved_rooms(&[[3.0, 2.0]], &[square + quarter(0.8)]);
}

#[test]
fn a_straight_rest_of_millimeters_between_two_rounded_corners_encloses_its_room() {
    // A room of 6 by 3 m whose side of 3 m has both corners rounded with a radius of 1.498 m:
    // 4 mm of that side stay straight.
    let env = Env::new();
    let r = 1.498;
    env.thick([r, 0.0], [6.0, 0.0], 0.2, 0.0);
    env.thick([6.0, 0.0], [6.0, 3.0], 0.2, 0.0);
    env.thick([6.0, 3.0], [r, 3.0], 0.2, 0.0);
    env.thick([r, 3.0], [0.0, 3.0 - r], 0.2, QUARTER);
    env.thick([0.0, 3.0 - r], [0.0, r], 0.2, 0.0);
    env.thick([0.0, r], [r, 0.0], 0.2, QUARTER);
    // Between the inner faces 5.8 by 2.8 m; at each rounded corner the square of 1.398 m gives
    // way to the quarter circle of that radius.
    let inner = r - 0.1;
    let corner = inner * inner * (1.0 - std::f64::consts::PI / 4.0);
    env.curved_rooms(&[[3.0, 1.5]], &[5.8 * 2.8 - 2.0 * corner]);
}

#[test]
fn plans_of_straight_walls_that_closed_before_close_as_they_did() {
    let straight = |points: &[[f64; 2]], thickness: &[f64]| {
        let env = Env::new();
        for k in 0..points.len() {
            env.thick(
                points[k],
                points[(k + 1) % points.len()],
                thickness[k % thickness.len()],
                0.0,
            );
        }
        env
    };
    let only = |env: &Env, at: [f64; 2]| {
        env.run("archbuilder.room.place", json!({"points": [at]}))
            .unwrap();
        let rooms = env.rooms();
        assert_eq!(rooms.len(), 1);
        assert_eq!(rooms[0].state(), State::Enclosed);
        rooms[0].area().unwrap()
    };
    // A triangle 12 m long with 4 degrees at its tip: the walls fold back there, and their
    // faces meet 2.9 m before the tip. The room is the triangle 0.1 m inside the center lines.
    let half = 2.0_f64.to_radians().tan() * 12.0;
    let env = straight(&[[0.0, 0.0], [12.0, -half], [12.0, half]], &[0.2]);
    let leg = 12.0_f64.hypot(half);
    let (area, around) = (12.0 * half, 2.0 * leg + 2.0 * half);
    let inradius = 2.0 * area / around;
    assert!(close(
        only(&env, [11.0, 0.0]),
        area * ((inradius - 0.1) / inradius).powi(2)
    ));
    // A jog of 0.05 m between walls of two thicknesses: the faces on both sides of the jog
    // run past it.
    let env = straight(
        &[
            [0.0, 0.0],
            [4.0, 0.0],
            [4.0, 0.05],
            [5.0, 0.05],
            [5.0, 4.0],
            [0.0, 4.0],
        ],
        &[0.4, 0.3, 0.1, 0.4, 0.4, 0.4],
    );
    // Between the inner faces 4.6 by 3.6 m, and the strip of 0.95 by 0.1 m beside the jog, where
    // the thin wall leaves more room than the thick one before it.
    assert!(close(only(&env, [2.0, 2.0]), 4.6 * 3.6 + 0.95 * 0.1));
}

/// Room R: 0.2 m walls on their center lines, 5 x 4, with a 0.1 m partition at x = 3 and a room
/// on each side of it, 101 with its point close to it.
fn room_r(env: &Env) -> ObjectId {
    let c = [[0.0, 0.0], [5.0, 0.0], [5.0, 4.0], [0.0, 4.0]];
    for k in 0..4 {
        env.wall(c[k], c[(k + 1) % 4]);
    }
    let partition = env
        .run(
            "archbuilder.wall.create",
            json!({"start": [3.0, 0.0], "end": [3.0, 4.0], "thickness": 0.1}),
        )
        .unwrap()
        .value["wall"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();
    for point in [[2.8, 2.0], [4.0, 2.0]] {
        env.run("archbuilder.room.place", json!({"points": [point]}))
            .unwrap();
    }
    partition
}

fn points(env: &Env) -> Vec<[f64; 2]> {
    env.rooms().iter().map(|r| r.room.point).collect()
}

/// Moves the partition to x = 2.5 and says what became of the rooms: seated, left outside.
fn move_partition(env: &Env, partition: ObjectId) -> (Vec<ObjectId>, Vec<ObjectId>) {
    let before = env.document.snapshot();
    env.run(
        "archbuilder.modify.move",
        json!({"objects": [partition.to_string()], "displacement": [-0.5, 0.0]}),
    )
    .unwrap();
    let after = env.document.snapshot();
    let changed = arc_doc::undo::differences(&before, &after);
    room::seating(&before, &after, &changed)
}

#[test]
fn a19_a_room_keeps_its_space_when_the_partition_moves_across_its_point() {
    let env = Env::new();
    let partition = room_r(&env);
    let first = env.rooms()[0].id;
    let said = move_partition(&env, partition);
    assert_eq!(said, (vec![first], vec![]));
    let rooms = env.rooms();
    assert!(rooms[0].room.point[0] < 2.45, "{:?}", rooms[0].room.point);
    assert_eq!(rooms[1].room.point, [4.0, 2.0]);
    for room in &rooms {
        assert_eq!(room.state(), State::Enclosed);
        assert!(close(room.area().unwrap(), 2.35 * 3.8));
    }
    assert!(env.findings().is_empty());
    env.undo();
    assert_eq!(points(&env), [[2.8, 2.0], [4.0, 2.0]]);
}

#[test]
fn a_room_whose_space_holds_another_room_stays_and_is_named() {
    let env = Env::new();
    let partition = room_r(&env);
    let first = env.rooms()[0].id;
    // A third room beside 101, redundant there.
    env.run(
        "archbuilder.modify.copy",
        json!({"objects": [first.to_string()], "displacement": [-1.8, 0.0]}),
    )
    .unwrap();
    let said = move_partition(&env, partition);
    assert_eq!(said, (vec![], vec![first]));
    assert_eq!(env.rooms()[0].room.point, [2.8, 2.0]);
}

#[test]
fn a_pinned_room_stays_and_the_wall_still_moves() {
    let env = Env::new();
    let partition = room_r(&env);
    let first = env.rooms()[0].id;
    env.run(
        "archbuilder.element.pin",
        json!({"objects": [first.to_string()]}),
    )
    .unwrap();
    let said = move_partition(&env, partition);
    assert_eq!(said, (vec![], vec![first]));
    assert_eq!(env.rooms()[0].room.point, [2.8, 2.0]);
}
