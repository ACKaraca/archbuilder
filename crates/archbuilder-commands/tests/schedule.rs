//! The quantity schedule: the rows of a fixture house — walls, a door, a window, a floor, two
//! rooms and a railing — carry the hand-calculated base quantities of the quantity rules, and
//! the kinds that have no rule have no row (AB-SCHED-012, AB-SCHED-001's rows).

#![allow(clippy::unwrap_used, clippy::panic, reason = "test code")]

use std::sync::Arc;

use arc_base::ObjectId;
use arc_command::{Invocation, Invoker, Outcome, Permission, Session, Surface};
use arc_doc::graph::Evaluators;
use arc_doc::{Document, DocumentConfig, Snapshot};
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
        self.run("archbuilder.wall.create", json!({ "start": a, "end": b }))
            .unwrap()
            .value["wall"]
            .as_str()
            .unwrap()
            .parse()
            .unwrap()
    }

    /// The 10 x 6 house of 0.2 m center-line walls, with a partition at x = 5, a door and a
    /// window in the south wall, a floor in the west half, a room in each half and a railing
    /// beside it. Returns the rows of the finished fixture.
    fn house(&self) -> Vec<archbuilder_commands::schedule::Row> {
        let c = [[0.0, 0.0], [0.0, 6.0], [10.0, 6.0], [10.0, 0.0]];
        let south = self.wall(c[3], c[0]);
        self.wall(c[0], c[1]);
        self.wall(c[1], c[2]);
        self.wall(c[2], c[3]);
        self.wall([5.0, 0.0], [5.0, 6.0]);
        // Both openings in the south wall, apart from each other.
        self.run(
            "archbuilder.door.place",
            json!({ "wall": south, "distance": 2.0 }),
        )
        .unwrap();
        self.run(
            "archbuilder.window.place",
            json!({ "wall": south, "distance": 6.0, "sill": 1.0, "height": 1.2 }),
        )
        .unwrap();
        self.run("archbuilder.floor.create", json!({ "picks": [[2.5, 3.0]] }))
            .unwrap();
        self.run("archbuilder.room.place_all", json!({})).unwrap();
        self.run(
            "archbuilder.railing.create",
            json!({ "points": [[0.0, -1.0], [4.0, -1.0]] }),
        )
        .unwrap();
        archbuilder_commands::schedule::rows(&self.document.snapshot())
    }
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1.0e-9
}

fn number(row: &archbuilder_commands::schedule::Row, measure: &str) -> f64 {
    match measure {
        "length" => row.length,
        "width" => row.width,
        "height" => row.height,
        "perimeter" => row.perimeter,
        "net_area" => row.net_area,
        "gross_area" => row.gross_area,
        "side_area" => row.side_area,
        "projected_area" => row.projected_area,
        "net_volume" => row.net_volume,
        "gross_volume" => row.gross_volume,
        _ => None,
    }
    .unwrap_or(f64::NAN)
}

fn of_kind<'a>(
    rows: &'a [archbuilder_commands::schedule::Row],
    kind: &str,
) -> Vec<&'a archbuilder_commands::schedule::Row> {
    rows.iter().filter(|r| r.kind == kind).collect()
}

/// Every row names its element, and the kinds come in the schedule's fixed order.
#[test]
fn the_fixture_house_has_one_row_per_element_in_kind_order() {
    let env = Env::new();
    let rows = env.house();
    let kinds: Vec<&str> = rows.iter().map(|r| r.kind.as_str()).collect();
    let at = |key: &str| {
        kinds
            .iter()
            .position(|k| *k == key)
            .unwrap_or_else(|| panic!("no {key} row"))
    };
    assert!(at("archbuilder.wall") < at("archbuilder.door"));
    assert!(at("archbuilder.door") < at("archbuilder.floor"));
    assert!(at("archbuilder.floor") < at("archbuilder.room"));
    assert!(at("archbuilder.room") < at("archbuilder.railing"));
    // Five walls, a door, a window, a floor, two rooms and a railing.
    assert_eq!(
        kinds.iter().filter(|k| **k == "archbuilder.wall").count(),
        5
    );
    assert_eq!(rows.len(), 11, "{kinds:?}");
    for row in &rows {
        assert!(!row.id.is_empty() && !row.name.is_empty(), "{row:?}");
    }
}

/// The walls: the baseline, the footprint and the side face; the openings cut the net volume.
#[test]
fn the_fixture_house_schedules_its_walls_and_openings() {
    let env = Env::new();
    let rows = env.house();

    // The south wall: 10 m, 0.2 m thick, 3 m high; the door and the window cut its net volume:
    // 0.9 x 2.1 and 1.2 x 1.2 openings through 0.2 m.
    let cut = 0.9 * 2.1 * 0.2 + 1.2 * 1.2 * 0.2;
    let hosting = rows
        .iter()
        .find(|r| {
            r.kind == "archbuilder.wall"
                && close(number(r, "gross_volume") - number(r, "net_volume"), cut)
        })
        .unwrap();
    assert!(close(number(hosting, "length"), 10.0));
    assert!(close(number(hosting, "width"), 0.2));
    assert!(close(number(hosting, "height"), 3.0));
    assert!(close(number(hosting, "net_area"), 2.0));
    assert!(close(number(hosting, "side_area"), 30.0));
    // A wall without openings: net and gross are the same layers.
    let plain = rows
        .iter()
        .find(|r| r.kind == "archbuilder.wall" && close(number(r, "length"), 6.0))
        .unwrap();
    assert!(close(
        number(plain, "net_volume"),
        number(plain, "gross_volume")
    ));

    // The door and the window: the measures of their openings.
    let door = of_kind(&rows, "archbuilder.door")[0];
    assert!(close(number(door, "width"), 0.9));
    assert!(close(number(door, "height"), 2.1));
    assert!(close(number(door, "net_area"), 0.9 * 2.1));
    let window = of_kind(&rows, "archbuilder.window")[0];
    assert!(close(number(window, "width"), 1.2));
    assert!(close(number(window, "height"), 1.2));
    assert!(close(number(window, "net_area"), 1.2 * 1.2));
}

/// The floor, the rooms and the railing of the west half of the house.
#[test]
fn the_fixture_house_schedules_its_floor_rooms_and_railing() {
    let env = Env::new();
    let rows = env.house();

    // The floor: 4.8 x 5.8 between the wall faces, 0.2 m thick, no hole: net is gross.
    let floor = of_kind(&rows, "archbuilder.floor")[0];
    assert!(close(number(floor, "width"), 0.2));
    assert!(close(number(floor, "perimeter"), 2.0 * (4.8 + 5.8)));
    assert!(close(number(floor, "net_area"), 4.8 * 5.8));
    assert!(close(number(floor, "gross_area"), 4.8 * 5.8));
    assert!(close(number(floor, "net_volume"), 4.8 * 5.8 * 0.2));
    assert!(close(number(floor, "gross_volume"), 4.8 * 5.8 * 0.2));

    // Both rooms: 4.8 x 5.8 clear, 5.0 x 6.0 to the wall center lines, 3 m high.
    let rooms = of_kind(&rows, "archbuilder.room");
    assert_eq!(rooms.len(), 2);
    for room in rooms {
        assert!(close(number(room, "net_area"), 4.8 * 5.8), "{room:?}");
        assert!(close(number(room, "perimeter"), 2.0 * (4.8 + 5.8)));
        assert!(close(number(room, "gross_area"), 5.0 * 6.0));
        assert!(close(number(room, "height"), 3.0));
        assert!(close(number(room, "net_volume"), 4.8 * 5.8 * 3.0));
        assert!(close(number(room, "gross_volume"), 5.0 * 6.0 * 3.0));
    }

    // The railing: a straight 4 m path.
    let railing = of_kind(&rows, "archbuilder.railing")[0];
    assert!(close(number(railing, "length"), 4.0));
}

/// The schedule command returns the rows; a measure the kind does not have is null.
#[test]
fn the_schedule_command_returns_the_rows_of_the_derived_document() {
    let env = Env::new();
    env.wall([0.0, 0.0], [10.0, 0.0]);
    env.wall([0.0, 6.0], [10.0, 6.0]);
    let made = env
        .run("archbuilder.model.schedule", json!({}))
        .unwrap()
        .value;
    let rows = made.as_array().unwrap();
    assert_eq!(rows.len(), 2, "{rows:?}");
    let wall = &rows[0];
    assert_eq!(wall["kind"], "archbuilder.wall");
    assert!(wall["length"].as_f64().is_some_and(|l| close(l, 10.0)));
    assert!(wall["perimeter"].is_null() && wall["projected_area"].is_null());
    // The wall's own type, the generic one the command gave it.
    assert!(!wall["type_name"].as_str().unwrap_or("").is_empty());
}

/// A wall whose top follows a roof is as high as its solid under the roof, the same height the
/// IFC quantity set reads from the rule.
#[test]
fn a_wall_attached_to_a_roof_is_as_high_as_its_clipped_solid() {
    let env = Env::new();
    let c = [[0.0, 0.0], [0.0, 6.0], [10.0, 6.0], [10.0, 0.0]];
    let walls: Vec<ObjectId> = (0..4).map(|k| env.wall(c[k], c[(k + 1) % 4])).collect();
    let made = env
        .run(
            "archbuilder.roof.create",
            json!({"picks": [[5.0, 3.0]], "slope": std::f64::consts::FRAC_PI_4}),
        )
        .unwrap();
    let roof = made.value["roof"].as_str().unwrap().to_owned();
    let gables: Vec<usize> = {
        let snapshot = env.document.snapshot();
        let object = archbuilder_model::spatial::get(&snapshot, roof.parse().unwrap()).unwrap();
        let f = archbuilder_model::roof::Derived::of(&snapshot, &object)
            .unwrap()
            .surface
            .footprint;
        (0..f.len())
            .filter(|&k| (f[k][0] - f[(k + 1) % f.len()][0]).abs() < 1e-9)
            .collect()
    };
    env.run(
        "archbuilder.roof.set_edge",
        json!({"roof": roof, "edges": gables, "sloped": false}),
    )
    .unwrap();
    let height = |env: &Env| {
        let rows = archbuilder_commands::schedule::rows(&env.document.snapshot());
        let row = rows.iter().find(|r| r.id == walls[0].to_string()).unwrap();
        number(row, "height")
    };
    assert!(close(height(&env), 3.0));
    env.run("archbuilder.wall.attach_top", json!({"walls": [walls[0]]}))
        .unwrap();
    // Under the ridge of the 6.2 m wide 45 degree gable the wall is 6.1 m high.
    assert!((height(&env) - 6.1).abs() < 1.0e-6, "{}", height(&env));
}
