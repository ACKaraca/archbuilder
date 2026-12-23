//! Face regions (`archbuilder.face.*`, `archbuilder_model::face_region`). The test named `a35_…`
//! is the acceptance scenario of `docs/product/editing-behavior.md`, section 10.

#![allow(clippy::unwrap_used, clippy::panic, reason = "test code")]

mod common;

use arc_base::ObjectId;
use archbuilder_model::types::FACE_REGION;
use archbuilder_model::{face_region, schedule, spatial};
use common::Env;
use serde_json::{Value as Json, json};

fn id(v: &Json) -> ObjectId {
    v.as_str().unwrap().parse().unwrap()
}

fn run(env: &Env, command: &str, params: Json) -> Json {
    env.run(command, params).unwrap().value
}

fn close(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-6, "{a} vs {b}");
}

/// A wall face 5.00 x 3.00 with one door 0.90 x 2.10 from 2.0 to 2.9 along it.
fn wall_with_door(env: &Env) -> ObjectId {
    let wall = id(&run(
        env,
        "archbuilder.wall.create",
        json!({"start": [0.0, 0.0], "end": [5.0, 0.0], "thickness": 0.2, "height": 3.0}),
    )["wall"]);
    run(
        env,
        "archbuilder.door.place",
        json!({"wall": wall, "distance": 2.45, "width": 0.9, "height": 2.1}),
    );
    wall
}

/// The exterior face of the takeoff: net, painted, remaining, and the rows of its regions.
fn exterior(env: &Env, wall: ObjectId) -> Json {
    run(env, "archbuilder.face.takeoff", json!({"host": wall}))["faces"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["face"] == "exterior")
        .unwrap()
        .clone()
}

/// The area of the material takeoff row of `material`.
fn takeoff_area(env: &Env, material: &str) -> f64 {
    schedule::takeoff(&env.snapshot())
        .iter()
        .find(|row| row.material == material)
        .map_or(0.0, |row| row.area)
}

#[test]
fn a35_a_painted_band_and_the_remaining_finish_add_up_to_the_net_face() {
    let env = Env::new();
    let wall = wall_with_door(&env);
    close(exterior(&env, wall)["net"].as_f64().unwrap(), 15.0 - 1.89);
    let whole = takeoff_area(&env, "Generic");
    close(whole, 15.0 - 1.89);
    // Split the face at 1.20 above the base over its full width and paint the lower band.
    let before = env.dump();
    let split = run(
        &env,
        "archbuilder.face.split",
        json!({"host": wall, "face": "exterior", "height": 1.2}),
    );
    let lower = id(&split["regions"][0]);
    run(
        &env,
        "archbuilder.face.paint",
        json!({"region": lower, "material": "Tile"}),
    );
    let face = exterior(&env, wall);
    // Painted 5.00 x 1.20 - 0.90 x 1.20; remaining 15.00 - 1.89 - 4.92; with the door, 15.00.
    close(face["painted"].as_f64().unwrap(), 4.92);
    close(face["remaining"].as_f64().unwrap(), 8.19);
    close(
        face["painted"].as_f64().unwrap() + face["remaining"].as_f64().unwrap() + 1.89,
        15.0,
    );
    // The upper band is a region without a material: it divides the face and paints nothing.
    assert_eq!(face["regions"].as_array().unwrap().len(), 2);
    close(
        face["regions"][1]["area"].as_f64().unwrap(),
        5.0 * 1.8 - 0.9 * 0.9,
    );
    // The material takeoff counts the same: the tile, and the wall's own finish less the tile.
    close(takeoff_area(&env, "Tile"), 4.92);
    close(takeoff_area(&env, "Generic"), 8.19);
    // Shorten the wall to 4.00: the band is clipped to the face, the door still inside.
    run(
        &env,
        "archbuilder.wall.set_length",
        json!({"wall": wall, "length": 4.0, "fixed": "start"}),
    );
    let short = exterior(&env, wall);
    close(short["painted"].as_f64().unwrap(), 3.72);
    assert_eq!(short["regions"].as_array().unwrap().len(), 2);
    // Lengthen back to 5.00: the same band again.
    run(
        &env,
        "archbuilder.wall.set_length",
        json!({"wall": wall, "length": 5.0, "fixed": "start"}),
    );
    close(exterior(&env, wall)["painted"].as_f64().unwrap(), 4.92);
    // Clearing the material keeps the region; four undo steps and the split are undone to the
    // start.
    run(&env, "archbuilder.face.clear", json!({"region": lower}));
    close(exterior(&env, wall)["painted"].as_f64().unwrap(), 0.0);
    close(takeoff_area(&env, "Generic"), whole);
    for _ in 0..5 {
        env.document.undo().wait().unwrap();
    }
    assert_eq!(env.dump(), before);
}

#[test]
fn the_later_region_wins_and_a_region_off_the_face_is_listed_as_hidden() {
    let env = Env::new();
    let wall = wall_with_door(&env);
    let region = |outline: Json, material: &str| {
        id(&run(
            &env,
            "archbuilder.face.region",
            json!({"host": wall, "face": "interior", "outline": outline, "material": material}),
        )["regions"][0])
    };
    // Two squares of 1 m on the interior side that overlap by half, clear of the door.
    let first = region(
        json!([[3.0, 0.0], [4.0, 0.0], [4.0, 1.0], [3.0, 1.0]]),
        "Paint A",
    );
    let second = region(
        json!([[3.5, 0.0], [4.5, 0.0], [4.5, 1.0], [3.5, 1.0]]),
        "Paint B",
    );
    // One beyond the end of the wall: nothing of it is on the face.
    let beyond = region(
        json!([[6.0, 0.0], [7.0, 0.0], [7.0, 1.0], [6.0, 1.0]]),
        "Paint C",
    );
    let s = env.snapshot();
    let painted = face_region::painted(&s, &spatial::get(&s, wall).unwrap());
    let area = |id: ObjectId| painted.iter().find(|p| p.region == id).unwrap().area;
    close(area(first).unwrap(), 0.5);
    close(area(second).unwrap(), 1.0);
    close(area(beyond).unwrap(), 0.0);
    let faces = run(&env, "archbuilder.face.takeoff", json!({"host": wall}));
    let interior = faces["faces"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["face"] == "interior")
        .unwrap();
    assert_eq!(interior["regions"][2]["hidden"], true);
    close(interior["painted"].as_f64().unwrap(), 1.5);
    // The wall grows past it: the hidden region comes back.
    run(
        &env,
        "archbuilder.wall.set_length",
        json!({"wall": wall, "length": 8.0, "fixed": "start"}),
    );
    let s = env.snapshot();
    let painted = face_region::painted(&s, &spatial::get(&s, wall).unwrap());
    close(painted[2].area.unwrap(), 1.0);
    // A new outline, the whole face, and removal.
    run(
        &env,
        "archbuilder.face.set_outline",
        json!({"region": first, "outline": [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]]}),
    );
    let s = env.snapshot();
    close(
        face_region::painted(&s, &spatial::get(&s, wall).unwrap())[0]
            .area
            .unwrap(),
        1.0,
    );
    run(&env, "archbuilder.face.remove", json!({"region": second}));
    assert_eq!(spatial::objects(&env.snapshot(), FACE_REGION).len(), 2);
    // An outline that is no closed shape is refused.
    assert_eq!(
        env.run(
            "archbuilder.face.region",
            json!({"host": wall, "outline": [[0.0, 0.0], [1.0, 0.0]]})
        )
        .unwrap_err()
        .code(),
        "ab.cmd.face_outline"
    );
    // Deleting the wall takes its regions with it.
    run(&env, "archbuilder.wall.delete", json!({"walls": [wall]}));
    assert!(spatial::objects(&env.snapshot(), FACE_REGION).is_empty());
}

#[test]
fn regions_keep_their_place_when_the_start_moves_and_divide_with_a_split_wall() {
    let env = Env::new();
    let wall = wall_with_door(&env);
    // A square of 1 m from 3.5 to 4.5 along the wall.
    let square = id(&run(
        &env,
        "archbuilder.face.region",
        json!({"host": wall, "material": "Tile",
               "outline": [[3.5, 0.0], [4.5, 0.0], [4.5, 1.0], [3.5, 1.0]]}),
    )["regions"][0]);
    let outline = |env: &Env, id: ObjectId| {
        let s = env.snapshot();
        face_region::Region::of(&spatial::get(&s, id).unwrap())
            .unwrap()
            .outline
    };
    // The start moves 1 m along the wall: the square stays where it is in space.
    run(
        &env,
        "archbuilder.wall.move_end",
        json!({"wall": wall, "end": "start", "to": [1.0, 0.0]}),
    );
    assert_eq!(outline(&env, square)[0], [2.5, 0.0]);
    env.document.undo().wait().unwrap();
    assert_eq!(outline(&env, square)[0], [3.5, 0.0]);
    // Split at 4.0: each piece has its half of the square, and together they are the square.
    let made = run(&env, "archbuilder.wall.split", json!({"at": [4.0, 0.0]}));
    let second = id(&made["created"][0]);
    let s = env.snapshot();
    let area = |wall: ObjectId| -> f64 {
        face_region::painted(&s, &spatial::get(&s, wall).unwrap())
            .iter()
            .filter_map(|p| p.area)
            .sum()
    };
    close(area(wall), 0.5);
    close(area(second), 0.5);
    assert_eq!(spatial::objects(&s, FACE_REGION).len(), 2);
}
