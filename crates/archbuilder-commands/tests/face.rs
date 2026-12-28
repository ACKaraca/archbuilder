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

// The findings of the review of face regions follow: each test fails without its fix.

fn plain_wall(env: &Env, start: [f64; 2], end: [f64; 2]) -> ObjectId {
    id(&run(
        env,
        "archbuilder.wall.create",
        json!({"start": start, "end": end, "thickness": 0.2, "height": 3.0}),
    )["wall"])
}

/// A region 1 m high from `from` to `to` along the face `face` of `wall`, of `material`.
fn band(env: &Env, wall: ObjectId, face: &str, (from, to): (f64, f64), material: &str) -> ObjectId {
    id(&run(
        env,
        "archbuilder.face.region",
        json!({"host": wall, "face": face, "material": material,
               "outline": [[from, 0.0], [to, 0.0], [to, 1.0], [from, 1.0]]}),
    )["regions"][0])
}

fn region_of(env: &Env, region: ObjectId) -> face_region::Region {
    let s = env.snapshot();
    face_region::Region::of(&spatial::get(&s, region).unwrap()).unwrap()
}

/// The stretch of the face the outline of `region` covers, and whether it runs counter-clockwise.
fn stretch(env: &Env, region: ObjectId) -> (f64, f64, bool) {
    let outline = region_of(env, region).outline;
    let low = outline.iter().map(|p| p[0]).fold(f64::MAX, f64::min);
    let high = outline.iter().map(|p| p[0]).fold(f64::MIN, f64::max);
    let twice: f64 = (0..outline.len())
        .map(|k| {
            let (a, b) = (outline[k], outline[(k + 1) % outline.len()]);
            a[0] * b[1] - b[0] * a[1]
        })
        .sum();
    (low, high, twice > 0.0)
}

fn spans(env: &Env, region: ObjectId, from: f64, to: f64) {
    let (low, high, positive) = stretch(env, region);
    assert!(
        (low - from).abs() < 1e-9 && (high - to).abs() < 1e-9 && positive,
        "{low}..{high}, counter-clockwise {positive}, for {from}..{to}"
    );
}

/// The painted area of the regions of `wall`.
fn painted(env: &Env, wall: ObjectId) -> f64 {
    let s = env.snapshot();
    face_region::painted(&s, &spatial::get(&s, wall).unwrap())
        .iter()
        .filter(|p| !p.material.is_empty())
        .filter_map(|p| p.area)
        .sum()
}

#[test]
fn a_wall_moved_turned_mirrored_or_flipped_keeps_its_regions_where_they_are_on_it() {
    let env = Env::new();
    let wall = plain_wall(&env, [0.0, 0.0], [5.0, 0.0]);
    let tile = band(&env, wall, "exterior", (1.0, 2.0), "Tile");
    let objects = json!([wall]);
    // A move and a rotation take the wall as a whole: the region is where it was on it.
    run(
        &env,
        "archbuilder.modify.move",
        json!({"objects": objects, "displacement": [10.0, 0.0]}),
    );
    spans(&env, tile, 1.0, 2.0);
    run(
        &env,
        "archbuilder.modify.rotate",
        json!({"objects": objects, "base": [12.5, 0.0], "angle": "180 deg"}),
    );
    spans(&env, tile, 1.0, 2.0);
    close(painted(&env, wall), 1.0);
    env.document.undo().wait().unwrap();
    env.document.undo().wait().unwrap();
    // Mirrored in place about x = 6, the wall is stored end for end from (12, 0) to (7, 0): the
    // region, 1 to 2 m from the old start, is 3 to 4 m from the new one.
    run(
        &env,
        "archbuilder.modify.mirror",
        json!({"objects": objects, "axis": [[6.0, 0.0], [6.0, 1.0]], "keep": false}),
    );
    spans(&env, tile, 3.0, 4.0);
    close(painted(&env, wall), 1.0);
    env.document.undo().wait().unwrap();
    spans(&env, tile, 1.0, 2.0);
    // A flip reverses the baseline: the region goes with its side, measured from the new start.
    run(&env, "archbuilder.wall.flip", json!({"walls": objects}));
    spans(&env, tile, 3.0, 4.0);
    assert_eq!(region_of(&env, tile).face, face_region::Face::Exterior);
    env.document.undo().wait().unwrap();
    spans(&env, tile, 1.0, 2.0);
}

#[test]
fn a_trim_at_the_start_and_the_start_of_an_arc_keep_the_regions_in_place() {
    let env = Env::new();
    let wall = plain_wall(&env, [0.0, 0.0], [5.0, 0.0]);
    plain_wall(&env, [1.0, -2.0], [1.0, 2.0]);
    let tile = band(&env, wall, "exterior", (3.5, 4.5), "Tile");
    // Trimmed at x = 1, keeping the long part: the start is 1 m further along.
    run(
        &env,
        "archbuilder.modify.trim_to",
        json!({"boundary": [1.0, 1.5], "targets": [[3.0, 0.0]]}),
    );
    spans(&env, tile, 2.5, 3.5);
    close(painted(&env, wall), 1.0);
    // An arc whose start slides a quarter of its half circle along it.
    let env = Env::new();
    let arc = common::arc(&env);
    let length = {
        let s = env.snapshot();
        archbuilder_model::wall::Wall::from_values(&spatial::get(&s, arc).unwrap().values)
            .unwrap()
            .length()
    };
    let tile = band(
        &env,
        arc,
        "exterior",
        (length / 2.0, length / 2.0 + 1.0),
        "Tile",
    );
    run(
        &env,
        "archbuilder.wall.set_length",
        json!({"wall": arc, "length": length * 0.75, "fixed": "end"}),
    );
    spans(&env, tile, length / 4.0, length / 4.0 + 1.0);
}

#[test]
fn merged_walls_keep_the_regions_of_both_where_they_were() {
    for reversed in [false, true] {
        let env = Env::new();
        let first = plain_wall(&env, [0.0, 0.0], [2.0, 0.0]);
        let second = if reversed {
            plain_wall(&env, [5.0, 0.0], [2.0, 0.0])
        } else {
            plain_wall(&env, [2.0, 0.0], [5.0, 0.0])
        };
        // Wood on the whole exterior of the first, Tile 1 to 2 m along the second (seen from
        // the first wall's start: 3 to 4 m, or 4 to 5 m for the wall drawn the other way).
        let wood = id(&run(
            &env,
            "archbuilder.face.paint",
            json!({"host": first, "face": "exterior", "material": "Wood"}),
        )["regions"][0]);
        let tile = band(&env, second, "exterior", (1.0, 2.0), "Tile");
        run(
            &env,
            "archbuilder.wall.merge",
            json!({"first": [1.0, 0.0], "other": [3.0, 0.0]}),
        );
        let s = env.snapshot();
        assert_eq!(spatial::objects(&s, FACE_REGION).len(), 2);
        assert_eq!(region_of(&env, wood).host, first);
        assert_eq!(region_of(&env, tile).host, first);
        // The Wood covers the 2 m its wall had, and the Tile its square meter, on the side it
        // was on.
        let (low, high, _) = stretch(&env, wood);
        assert!(
            low.abs() < 1e-9 && (high - 2.0).abs() < 1e-9,
            "{low}..{high}"
        );
        if reversed {
            spans(&env, tile, 3.0, 4.0);
            assert_eq!(region_of(&env, tile).face, face_region::Face::Interior);
        } else {
            spans(&env, tile, 3.0, 4.0);
            assert_eq!(region_of(&env, tile).face, face_region::Face::Exterior);
        }
        close(painted(&env, first), 2.0 * 3.0 + 1.0);
    }
}

#[test]
fn copies_pastes_and_group_instances_take_the_regions_of_their_walls() {
    let env = Env::new();
    let wall = plain_wall(&env, [0.0, 0.0], [5.0, 0.0]);
    band(&env, wall, "exterior", (1.0, 2.0), "Tile");
    let walls_painted = |env: &Env| -> Vec<f64> {
        common::walls(env)
            .iter()
            .map(|w| painted(env, w.id))
            .collect()
    };
    run(
        &env,
        "archbuilder.modify.copy",
        json!({"objects": [wall], "displacement": [0.0, 5.0]}),
    );
    assert_eq!(walls_painted(&env), [1.0, 1.0]);
    run(
        &env,
        "archbuilder.clipboard.paste",
        json!({"objects": [wall], "displacement": [0.0, 10.0]}),
    );
    assert_eq!(walls_painted(&env), [1.0, 1.0, 1.0]);
    // A mirrored copy is stored end for end, and its region with it.
    let mirrored = run(
        &env,
        "archbuilder.modify.mirror",
        json!({"objects": [wall], "axis": [[6.0, 0.0], [6.0, 1.0]], "keep": true}),
    );
    let copy = id(&mirrored["created"][0]);
    let s = env.snapshot();
    let of_copy = face_region::of_host(&s, copy);
    assert_eq!(of_copy.len(), 1);
    spans(&env, of_copy[0].id, 3.0, 4.0);
    // An instance of a group made of the wall has the region, and it is listed once per wall.
    let group = run(&env, "archbuilder.group.create", json!({"ids": [wall]}));
    let storey = common::walls(&env)[0].header.owner;
    run(
        &env,
        "archbuilder.group.place",
        json!({"group": group["group"], "storey": storey, "origin": [0.0, 20.0]}),
    );
    assert_eq!(walls_painted(&env), [1.0, 1.0, 1.0, 1.0, 1.0]);
}

#[test]
fn a_wall_of_one_layer_painted_on_both_sides_leaves_nothing_of_its_row_and_never_less() {
    let env = Env::new();
    let wall = plain_wall(&env, [0.0, 0.0], [5.0, 0.0]);
    close(takeoff_area(&env, "Generic"), 15.0);
    for face in ["exterior", "interior"] {
        run(
            &env,
            "archbuilder.face.paint",
            json!({"host": wall, "face": face, "material": "Tile"}),
        );
    }
    close(takeoff_area(&env, "Tile"), 30.0);
    close(takeoff_area(&env, "Generic"), 0.0);
    // A column joined into the wall takes its width out of both painted sides.
    let column = id(&run(
        &env,
        "archbuilder.column.create",
        json!({"at": [2.5, 0.0], "section": "40x40", "height": 3.0}),
    )["member"]);
    run(
        &env,
        "archbuilder.body.join",
        json!({"first": wall, "second": column}),
    );
    close(painted(&env, wall), 2.0 * (15.0 - 0.4 * 3.0));
    close(takeoff_area(&env, "Tile"), 2.0 * (15.0 - 0.4 * 3.0));
}

#[test]
fn a_region_without_a_material_takes_nothing_from_a_painted_one() {
    let env = Env::new();
    let wall = plain_wall(&env, [0.0, 0.0], [5.0, 0.0]);
    let split = run(
        &env,
        "archbuilder.face.split",
        json!({"host": wall, "height": 1.2}),
    );
    run(
        &env,
        "archbuilder.face.paint",
        json!({"region": split["regions"][0], "material": "Tile"}),
    );
    close(painted(&env, wall), 6.0);
    // A second split only divides the face: the painted band is as it was.
    run(
        &env,
        "archbuilder.face.split",
        json!({"host": wall, "height": 2.0}),
    );
    close(painted(&env, wall), 6.0);
    close(takeoff_area(&env, "Tile"), 6.0);
}

// The findings of the second review of face regions follow.

/// Where each painted region of the walls stands: the lowest distance of its outline along its
/// wall, by the y of the wall's start, sorted.
fn tiles_by_wall(env: &Env) -> Vec<(f64, f64)> {
    let s = env.snapshot();
    let mut out = Vec::new();
    for wall in common::walls(env) {
        let line = archbuilder_model::wall::Wall::from_values(&wall.values).unwrap();
        for region in face_region::of_host(&s, wall.id) {
            let low = region.outline.iter().map(|p| p[0]).fold(f64::MAX, f64::min);
            out.push((
                line.start[1].min(line.end[1]),
                (low * 1000.0).round() / 1000.0,
            ));
        }
    }
    out.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
    out
}

#[test]
fn a_separated_instance_keeps_its_regions_and_an_edit_takes_them_to_every_instance() {
    let env = Env::new();
    let wall = plain_wall(&env, [0.0, 0.0], [6.0, 0.0]);
    band(&env, wall, "exterior", (1.0, 2.0), "Tile");
    let group = run(&env, "archbuilder.group.create", json!({"ids": [wall]}));
    let storey = common::walls(&env)[0].header.owner;
    let place = |y: f64, mirror: bool| {
        id(&run(
            &env,
            "archbuilder.group.place",
            json!({"group": group["group"], "storey": storey, "origin": [0.0, y], "mirror": mirror}),
        )["instance"])
    };
    let (first, second, mirrored) = (place(10.0, false), place(20.0, false), place(30.0, true));
    let wall_at = |y: f64| {
        common::walls(&env)
            .iter()
            .find(|w| {
                archbuilder_model::wall::Wall::from_values(&w.values)
                    .is_some_and(|l| (l.start[1] - y).abs() < 0.5)
            })
            .unwrap()
            .id
    };
    // The start of the first instance's wall moves half a meter along it: its tile keeps its
    // place, 0.5 to 1.5 m from the new start. Taken over, every instance has the shorter wall
    // with the tile 0.5 m from its start (a mirrored wall is stored end for end: 4 m from it).
    run(
        &env,
        "archbuilder.wall.move_end",
        json!({"wall": wall_at(10.0), "end": "start", "to": [0.5, 10.0]}),
    );
    run(&env, "archbuilder.group.edit", json!({"instance": first}));
    assert_eq!(
        tiles_by_wall(&env),
        [(0.0, 1.0), (10.0, 0.5), (20.0, 0.5), (30.0, 4.0)]
    );
    for y in [10.0, 20.0, 30.0] {
        close(painted(&env, wall_at(y)), 1.0);
    }
    // Painted in the mirrored instance and taken over: the others have the new region where the
    // mirror of it is.
    band(&env, wall_at(30.0), "interior", (0.0, 1.0), "Wood");
    run(
        &env,
        "archbuilder.group.edit",
        json!({"instance": mirrored}),
    );
    assert_eq!(
        tiles_by_wall(&env),
        [
            (0.0, 1.0),
            (10.0, 0.5),
            (10.0, 4.5),
            (20.0, 0.5),
            (20.0, 4.5),
            (30.0, 0.0),
            (30.0, 4.0)
        ]
    );
    // Separated, the elements keep their regions.
    run(
        &env,
        "archbuilder.group.separate",
        json!({"instance": second}),
    );
    close(painted(&env, wall_at(20.0)), 2.0);
    assert_eq!(tiles_by_wall(&env).len(), 7);
}

#[test]
fn merged_walls_keep_a_band_on_the_wall_that_had_it() {
    let env = Env::new();
    let first = plain_wall(&env, [0.0, 0.0], [2.0, 0.0]);
    plain_wall(&env, [2.0, 0.0], [5.0, 0.0]);
    let split = run(
        &env,
        "archbuilder.face.split",
        json!({"host": first, "height": 1.2}),
    );
    run(
        &env,
        "archbuilder.face.paint",
        json!({"region": split["regions"][0], "material": "Tile"}),
    );
    close(painted(&env, first), 2.4);
    run(
        &env,
        "archbuilder.wall.merge",
        json!({"first": [1.0, 0.0], "other": [3.0, 0.0]}),
    );
    close(painted(&env, first), 2.4);
    // Merged into the other wall, the band is still on the 2 m it was on.
    env.document.undo().wait().unwrap();
    run(
        &env,
        "archbuilder.wall.merge",
        json!({"first": [3.0, 0.0], "other": [1.0, 0.0]}),
    );
    let merged = common::walls(&env)[0].id;
    close(painted(&env, merged), 2.4);
}

#[test]
fn a_region_that_is_none_is_left_out_of_a_paste_and_an_offset_copy_is_painted() {
    let env = Env::new();
    let wall = plain_wall(&env, [0.0, 0.0], [5.0, 0.0]);
    band(&env, wall, "exterior", (1.0, 2.0), "Tile");
    let mut content = archbuilder_commands::clip::capture(&env.snapshot(), &[wall]).unwrap();
    let regions = content["regions"].as_array_mut().unwrap();
    let good = regions[0].clone();
    let mut far = good.clone();
    far["outline"] = json!([[0.0, 0.0], [1.0e9, 0.0], [1.0, 1.0]]);
    let mut long = good.clone();
    long["material"] = json!("x".repeat(300));
    let mut none = good.clone();
    none["outline"] = json!([[0.0, 0.0], [1.0, 1.0]]);
    // An outline that cannot be read is no region, and above all not a whole face.
    let mut text = good.clone();
    text["outline"] = json!("everything");
    let mut mixed = good.clone();
    mixed["outline"] = json!([[0.0, 0.0], "x", [1.0, 1.0]]);
    regions.extend([far, long, none, text, mixed]);
    let storey = common::walls(&env)[0].header.owner;
    run(
        &env,
        "archbuilder.clipboard.paste",
        json!({"content": content, "displacement": [0.0, 10.0], "storey": storey}),
    );
    // The wall and its one good region are pasted.
    assert_eq!(spatial::objects(&env.snapshot(), FACE_REGION).len(), 2);
    // An offset copy has the paint of its wall.
    let made = run(
        &env,
        "archbuilder.modify.offset",
        json!({"objects": [wall], "side": [2.0, -3.0], "distance": 3.0}),
    );
    let copy = id(&made["created"][0]);
    close(painted(&env, copy), 1.0);
}

// The findings of the third review of face regions in groups follow.

#[test]
fn a_left_out_wall_keeps_its_regions_in_the_group_and_paint_by_hand_refuses_another_edit() {
    let env = Env::new();
    let painted_wall = plain_wall(&env, [0.0, 0.0], [5.0, 0.0]);
    let other = plain_wall(&env, [0.0, 2.0], [5.0, 2.0]);
    band(&env, painted_wall, "exterior", (1.0, 2.0), "Tile");
    let group = run(
        &env,
        "archbuilder.group.create",
        json!({"ids": [painted_wall, other], "origin": [0.0, 0.0]}),
    );
    let storey = common::walls(&env)[0].header.owner;
    let place = |y: f64| {
        id(&run(
            &env,
            "archbuilder.group.place",
            json!({"group": group["group"], "storey": storey, "origin": [0.0, y]}),
        )["instance"])
    };
    // An instance at y has its painted wall at y and its other wall at y + 2.
    let (first, second) = (place(10.0), place(20.0));
    let wall_at = |y: f64| {
        common::walls(&env)
            .iter()
            .find(|w| {
                archbuilder_model::wall::Wall::from_values(&w.values)
                    .is_some_and(|l| (l.start[1] - y).abs() < 0.1)
            })
            .map(|w| w.id)
    };
    // The first instance leaves the painted wall out and is edited: the second keeps its tile,
    // and so does an instance placed afterwards.
    run(
        &env,
        "archbuilder.group.exclude",
        json!({"instance": first, "elements": [wall_at(10.0).unwrap()]}),
    );
    run(&env, "archbuilder.group.edit", json!({"instance": first}));
    assert!(wall_at(10.0).is_none());
    close(painted(&env, wall_at(20.0).unwrap()), 1.0);
    place(30.0);
    close(painted(&env, wall_at(30.0).unwrap()), 1.0);
    // Painted by hand in the second instance: an edit of the first would throw it away.
    band(&env, wall_at(22.0).unwrap(), "interior", (0.0, 1.0), "Wood");
    let before = env.dump();
    let refused = env.run("archbuilder.group.edit", json!({"instance": first}));
    assert_eq!(refused.unwrap_err().code(), "ab.cmd.group_edited");
    assert_eq!(env.dump(), before);
    // Edited where it was painted, it is taken for the group.
    run(&env, "archbuilder.group.edit", json!({"instance": second}));
    close(painted(&env, wall_at(32.0).unwrap()), 1.0);
}

// Face regions in 3D views and in elevations.

/// The solids of the painted regions of `wall`.
fn slabs(env: &Env, wall: ObjectId) -> Vec<face_region::Slab> {
    let s = env.snapshot();
    face_region::slabs(&s, &spatial::get(&s, wall).unwrap())
}

#[test]
fn a_painted_region_is_a_thin_solid_on_its_face_of_the_area_that_shows() {
    use archbuilder_model::face_region::PROUD;
    let env = Env::new();
    let wall = wall_with_door(&env);
    assert!(slabs(&env, wall).is_empty());
    // A band 1 m high over the whole exterior side: the door takes 0.9 m of it.
    band(&env, wall, "exterior", (0.0, 5.0), "Tile");
    let made = slabs(&env, wall);
    let volume: f64 = made.iter().map(|s| s.solid.volume()).sum();
    close(volume, painted(&env, wall) * PROUD);
    close(painted(&env, wall), 4.1);
    // It stands on the exterior face (0.1 m to the left of the baseline), proud of it, from the
    // base of the wall to 1 m.
    for slab in &made {
        let b = slab.solid.bounding_box();
        close(b.min().y, 0.1);
        close(b.max().y, 0.1 + PROUD);
        close(b.min().z, 0.0);
        close(b.max().z, 1.0);
        assert_eq!(slab.material, "Tile");
    }
    // The interior side: on the other face, proud of it the other way. A later region covers
    // the earlier one where they overlap, and a region without a material is no solid.
    band(&env, wall, "interior", (0.0, 1.0), "Wood");
    band(&env, wall, "interior", (0.5, 1.5), "Paint");
    run(
        &env,
        "archbuilder.face.region",
        json!({"host": wall, "face": "interior",
               "outline": [[3.0, 0.0], [4.0, 0.0], [4.0, 1.0], [3.0, 1.0]]}),
    );
    let made = slabs(&env, wall);
    let inside: Vec<_> = made
        .iter()
        .filter(|s| s.face == face_region::Face::Interior)
        .collect();
    assert_eq!(inside.len(), 2);
    for slab in &inside {
        let b = slab.solid.bounding_box();
        close(b.max().y, -0.1);
        close(b.min().y, -0.1 - PROUD);
    }
    let of = |material: &str| -> f64 {
        inside
            .iter()
            .filter(|s| s.material == material)
            .map(|s| s.solid.volume())
            .sum()
    };
    close(of("Wood"), 0.5 * PROUD);
    close(of("Paint"), 1.0 * PROUD);
    let all: f64 = made.iter().map(|s| s.solid.volume()).sum();
    close(all, painted(&env, wall) * PROUD);
}

#[test]
fn a_painted_region_of_a_curved_wall_follows_its_facets() {
    use archbuilder_model::face_region::PROUD;
    let env = Env::new();
    let wall = common::arc(&env);
    // The whole exterior side of a quarter circle.
    run(
        &env,
        "archbuilder.face.region",
        json!({"host": wall, "face": "exterior", "material": "Tile"}),
    );
    let made = slabs(&env, wall);
    assert!(made.len() > 4, "{}", made.len());
    let s = env.snapshot();
    let line = archbuilder_model::wall::Wall::from_values(&spatial::get(&s, wall).unwrap().values)
        .unwrap();
    let (_, high) = line.extent();
    // Each solid lies on the face. The exterior of this wall (counter-clockwise about the
    // origin) is on its left, toward the center: the points of the solids are at the radius of
    // that face, or proud of it toward the center, and never outside it.
    let face = 5.0 - high;
    for slab in &made {
        for v in slab.solid.vertices() {
            let r = v.x.hypot(v.y);
            assert!(r <= face + 1e-6 && r > face - PROUD - 0.06, "{r} vs {face}");
        }
    }
    // Their areas add up to the face, as the chords of the facets measure it.
    let volume: f64 = made.iter().map(|s| s.solid.volume()).sum();
    let area = volume / PROUD;
    let exact = painted(&env, wall);
    assert!(
        area > 0.9 * exact && area <= exact + 1e-6,
        "{area} vs {exact}"
    );
}

#[test]
fn an_elevation_has_the_outline_of_a_painted_region() {
    use arc_base::Cancel;
    use arc_draft::display::Shape;
    use archbuilder_model::plan::{self, FACE_KEY, Filter};
    let env = Env::new();
    // A house, so that the elevations have something to look at; the south wall runs along x
    // from right to left, so its exterior looks south.
    let c = [[0.0, 0.0], [0.0, 4.0], [6.0, 4.0], [6.0, 0.0]];
    let walls: Vec<ObjectId> = (0..4)
        .map(|k| plain_wall(&env, c[k], c[(k + 1) % 4]))
        .collect();
    let views = run(&env, "archbuilder.view.create_elevations", json!({}));
    // For each elevation (north, east, south, west) the lines of the regions of the wall that
    // lie above its base, as the height of each of their ends.
    let lines = |env: &Env, wall: ObjectId| -> Vec<Vec<(u32, f64, f64)>> {
        let s = env.snapshot();
        views["views"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| {
                let view = spatial::get(&s, id(v)).unwrap();
                let built =
                    plan::build_vertical(&s, &view, &Filter::default(), &Cancel::new()).unwrap();
                built
                    .links
                    .iter()
                    .zip(&built.list.primitives)
                    .filter(|(l, _)| l.source == wall && l.sub_key >= FACE_KEY)
                    .filter_map(|(l, p)| match &p.shape {
                        Shape::Stroke {
                            curve: arc_geom::Curve2::Segment(g),
                            ..
                        } => Some((l.sub_key, g.start().y, g.end().y)),
                        _ => None,
                    })
                    .filter(|(_, a, b)| a.max(*b) > 0.01)
                    .collect()
            })
            .collect()
    };
    let wall = walls[3];
    assert!(lines(&env, wall).iter().all(Vec::is_empty));
    // A band 1 m high on the exterior: the south elevation has its outline, with its upper
    // edge at 1 m; the north elevation, which looks at the back of the house, has none of it.
    band(&env, wall, "exterior", (1.0, 3.0), "Tile");
    let seen = lines(&env, wall);
    let top = |view: &[(u32, f64, f64)]| {
        view.iter()
            .filter(|(_, a, b)| (a - 1.0).abs() < 1e-6 && (b - 1.0).abs() < 1e-6)
            .count()
    };
    assert!(seen[2].len() >= 3 && top(&seen[2]) >= 1, "{:?}", seen[2]);
    assert!(seen[0].is_empty(), "{:?}", seen[0]);
    // A band on the interior side is inside the house: no elevation has a line of it.
    band(&env, wall, "interior", (1.0, 3.0), "Wood");
    let both = lines(&env, wall);
    assert!(
        both.iter().flatten().all(|(key, _, _)| *key == FACE_KEY),
        "{both:?}"
    );
    assert_eq!(both[2].len(), seen[2].len());
}

#[test]
fn an_elevation_draws_the_joints_of_the_texture_of_a_material() {
    use arc_base::Cancel;
    use arc_draft::display::Shape;
    use archbuilder_model::plan::{self, Filter, surface::JOINT_KEY};
    let env = Env::new();
    let c = [[0.0, 0.0], [0.0, 4.0], [6.0, 4.0], [6.0, 0.0]];
    let walls: Vec<ObjectId> = (0..4)
        .map(|k| plain_wall(&env, c[k], c[(k + 1) % 4]))
        .collect();
    let views = run(&env, "archbuilder.view.create_elevations", json!({}));
    let south = id(&views["views"][2]);
    band(&env, walls[3], "exterior", (1.0, 3.0), "Tile");
    // The level and the upright joints in the south elevation.
    let joints = || -> (Vec<f64>, usize) {
        let s = env.snapshot();
        let view = spatial::get(&s, south).unwrap();
        let built = plan::build_vertical(&s, &view, &Filter::default(), &Cancel::new()).unwrap();
        let (mut level, mut upright) = (Vec::new(), 0);
        for (link, primitive) in built.links.iter().zip(&built.list.primitives) {
            let Shape::Stroke {
                curve: arc_geom::Curve2::Segment(g),
                ..
            } = &primitive.shape
            else {
                continue;
            };
            if link.sub_key < JOINT_KEY {
                continue;
            }
            assert!(link.source == walls[3] || link.source == walls[1]);
            if (g.start().y - g.end().y).abs() < 1.0e-9 {
                level.push(g.start().y);
            } else {
                assert!((g.start().x - g.end().x).abs() < 1.0e-9);
                upright += 1;
            }
        }
        level.sort_by(f64::total_cmp);
        level.dedup_by(|a, b| (*a - *b).abs() < 1.0e-6);
        (level, upright)
    };
    assert_eq!(joints(), (Vec::new(), 0));
    run(
        &env,
        "archbuilder.material.create",
        json!({"name": "Tile", "texture": "tile"}),
    );
    // Tiles of 0.3 m on the band up to 1 m, whose upper part belongs to the wall.
    let (level, upright) = joints();
    for (k, at) in [0.3, 0.6, 0.9].into_iter().enumerate() {
        assert!(
            level.iter().any(|y| (y - at).abs() < 1.0e-6),
            "{k}: {level:?}"
        );
    }
    assert!(level.iter().all(|y| *y <= 1.0 + 1.0e-6), "{level:?}");
    assert!(upright >= 6, "{upright}");
}

#[test]
fn the_paint_of_a_wall_under_a_roof_ends_where_the_wall_ends() {
    let env = Env::new();
    // A house of 10 by 6 m under a hip roof of 30 degrees that starts at 3 m; one of its long
    // walls is 5 m high by itself and attached to the roof, which cuts it off near 3 m.
    let c = [[0.0, 0.0], [10.0, 0.0], [10.0, 6.0], [0.0, 6.0]];
    let walls: Vec<ObjectId> = (0..4)
        .map(|k| {
            id(&run(
                &env,
                "archbuilder.wall.create",
                json!({"start": c[k], "end": c[(k + 1) % 4], "thickness": 0.2,
                       "height": if k == 0 { 5.0 } else { 3.0 }}),
            )["wall"])
        })
        .collect();
    run(
        &env,
        "archbuilder.roof.create",
        json!({"picks": [[5.0, 3.0]], "slope": 30.0_f64.to_radians(), "base_offset": 3.0}),
    );
    let wall = walls[0];
    run(
        &env,
        "archbuilder.face.region",
        json!({"host": wall, "face": "interior", "material": "Paint"}),
    );
    let free = painted(&env, wall);
    close(free, 50.0);
    run(
        &env,
        "archbuilder.wall.attach_top",
        json!({"walls": [wall]}),
    );
    // Attached, the wall ends under the roof: its paint covers what is left of the side, and
    // the solid of the paint stands nowhere above the wall.
    let attached = painted(&env, wall);
    assert!(attached < 0.75 * free && attached > 20.0, "{attached}");
    let s = env.snapshot();
    let top = archbuilder_model::cleanup::wall_pieces(&s, &spatial::get(&s, wall).unwrap())
        .unwrap()
        .unwrap()
        .iter()
        .map(|p| p.solid.bounding_box().max().z)
        .fold(f64::MIN, f64::max);
    for slab in slabs(&env, wall) {
        let high = slab.solid.bounding_box().max().z;
        assert!(high <= top + 0.02, "{high} above {top}");
    }
    let volume: f64 = slabs(&env, wall).iter().map(|s| s.solid.volume()).sum();
    close(volume, attached * archbuilder_model::face_region::PROUD);
}

#[test]
fn the_paint_of_a_wall_that_reaches_up_to_its_roof_reaches_up_with_it() {
    let env = Env::new();
    // A house of 10 by 6 m whose walls are 2 m high by their records, under a hip roof that
    // starts at 3 m. A wall attached to the roof reaches up to its underside, and so does the
    // paint of its side: more than the 2 m of the record.
    let c = [[0.0, 0.0], [10.0, 0.0], [10.0, 6.0], [0.0, 6.0]];
    let walls: Vec<ObjectId> = (0..4)
        .map(|k| {
            id(&run(
                &env,
                "archbuilder.wall.create",
                json!({"start": c[k], "end": c[(k + 1) % 4], "thickness": 0.2, "height": 2.0}),
            )["wall"])
        })
        .collect();
    run(
        &env,
        "archbuilder.roof.create",
        json!({"picks": [[5.0, 3.0]], "slope": 30.0_f64.to_radians(), "base_offset": 3.0}),
    );
    let wall = walls[0];
    run(
        &env,
        "archbuilder.face.region",
        json!({"host": wall, "face": "exterior", "material": "Paint"}),
    );
    close(painted(&env, wall), 20.0);
    run(
        &env,
        "archbuilder.wall.attach_top",
        json!({"walls": [wall]}),
    );
    let s = env.snapshot();
    let top = archbuilder_model::cleanup::wall_pieces(&s, &spatial::get(&s, wall).unwrap())
        .unwrap()
        .unwrap()
        .iter()
        .map(|p| p.solid.bounding_box().max().z)
        .fold(f64::MIN, f64::max);
    assert!(top > 2.5, "{top}");
    let reached = painted(&env, wall);
    assert!(reached > 25.0, "{reached}");
    let high = slabs(&env, wall)
        .iter()
        .map(|slab| slab.solid.bounding_box().max().z)
        .fold(f64::MIN, f64::max);
    assert!((high - top).abs() < 0.2, "{high} vs {top}");
}
