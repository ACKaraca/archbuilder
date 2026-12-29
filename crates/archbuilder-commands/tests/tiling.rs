//! Tiles on the floor and the walls of a room and fixtures at the panels of a ceiling.

#![allow(clippy::unwrap_used, reason = "test code")]

mod common;

use archbuilder_model::schedule::{Category, Schedule, table};
use archbuilder_model::tiling::{self, Surface};
use archbuilder_model::{finish, spatial, types};
use common::Env;
use serde_json::{Value, json};

#[test]
fn a_room_counts_its_tiles_and_lamps_move_to_the_panels() {
    let env = Env::new();
    let run = |id: &str, p: Value| env.run(id, p).unwrap().value;
    let c = [[0.0, 0.0], [0.0, 6.0], [10.0, 6.0], [10.0, 0.0]];
    let mut wall = Value::Null;
    for k in 0..4 {
        wall = run(
            "archbuilder.wall.create",
            json!({"start": c[k], "end": c[(k + 1) % 4], "height": 3.0, "thickness": 0.2}),
        )["wall"]
            .clone();
    }
    run(
        "archbuilder.door.place",
        json!({"wall": wall, "distance": 3.0, "width": 1.0, "height": 2.0}),
    );
    let id = run("archbuilder.room.place", json!({"points": [[5.0, 3.0]]}))["rooms"][0]
        .as_str()
        .unwrap()
        .to_owned();
    let room = id.parse().unwrap();
    run(
        "archbuilder.room.set_tiling",
        json!({"rooms": [id], "surface": "floor", "length": 0.6}),
    );
    run(
        "archbuilder.room.set_tiling",
        json!({"rooms": [id], "surface": "walls", "length": 0.6, "width": 0.3}),
    );
    let s = env.snapshot();
    let rows = tiling::rows(&s);
    // 9.8 by 5.8 inside: 15 by 8 whole ones, one cut at each end of every row and column.
    let floor = rows.iter().find(|r| r.surface == Surface::Floor).unwrap();
    let laid = floor.laid.as_ref().unwrap();
    assert_eq!((laid.whole, laid.cut), (120, 50), "{laid:?}");
    assert!((laid.least.unwrap() - 0.4).abs() < 1.0e-6);
    // The walls less their openings, as the finishes measure them.
    let walls = rows.iter().find(|r| r.surface == Surface::Walls).unwrap();
    let area = walls.laid.as_ref().unwrap().area;
    let measured = finish::all(&s)[&room].walls;
    assert!((area - measured).abs() < 0.01, "{area} is not {measured}");
    let t = table(&s, &Schedule::new("T", Category::Tiles)).unwrap();
    assert_eq!(t.rows.len(), 2);

    // Without a length the surface has none.
    run(
        "archbuilder.room.set_tiling",
        json!({"rooms": [id], "surface": "walls"}),
    );
    assert_eq!(tiling::rows(&env.snapshot()).len(), 1);
    let far = env.run(
        "archbuilder.room.set_tiling",
        json!({"rooms": [id], "surface": "floor", "length": 60.0}),
    );
    assert!(far.is_err());

    assert_eq!(
        env.run("archbuilder.ceiling.align_fixtures", json!({}))
            .unwrap_err()
            .code(),
        "ab.cmd.no_ceiling_grid"
    );
    let ceiling = run(
        "archbuilder.ceiling.create",
        json!({"picks": [[5.0, 3.0]], "type": "Suspended grid 600 x 600"}),
    )["ceiling"]
        .clone();
    assert_eq!(
        run("archbuilder.ceiling.center_grid", json!({}))["ceilings"],
        1
    );
    let loaded = run("archbuilder.family.load_services", json!({}));
    let families = loaded["families"].as_array().unwrap();
    let lamp = families.iter().find(|f| f["key"] == "luminaire").unwrap();
    let placed = run(
        "archbuilder.component.place",
        json!({"type": lamp["types"][0]["id"], "point": [5.1, 3.2], "offset": 2.6}),
    )["component"]
        .clone();
    let moved = run("archbuilder.ceiling.align_fixtures", json!({}));
    assert_eq!(moved["fixtures"], 1);
    // A panel in the middle along, a joint in the middle across.
    let s = env.snapshot();
    let lamp = spatial::get(&s, placed.as_str().unwrap().parse().unwrap()).unwrap();
    let at = |k| types::meters(&lamp.values, k).unwrap();
    let (x, y) = (at(types::component::X), at(types::component::Y));
    assert!(
        (x - 5.0).abs() < 1.0e-6 && (y - 3.3).abs() < 1.0e-6,
        "{x} {y}"
    );
    let again = run(
        "archbuilder.ceiling.align_fixtures",
        json!({"ceilings": [ceiling]}),
    );
    assert_eq!(again["fixtures"], 0);
}
