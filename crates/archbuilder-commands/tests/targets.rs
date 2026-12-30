//! Limits of the plot, the room program, finishes by room and the numbering of elements.

#![allow(clippy::unwrap_used, clippy::panic, reason = "test code")]

mod common;

use archbuilder_model::schedule::{Category, Cell, Schedule, table};
use common::Env;
use serde_json::{Value, json};

/// A house of 8 by 6 to the middle of its walls, a wall across the middle, two rooms, a door
/// between them and one to the outside, and a plot of 20 by 10.
fn house() -> (Env, Vec<String>, String) {
    let env = Env::new();
    let run = |id: &str, p: Value| env.run(id, p).unwrap().value;
    let wall = |from: [f64; 2], to: [f64; 2]| {
        run(
            "archbuilder.wall.create",
            json!({"start": from, "end": to, "thickness": 0.2}),
        )["wall"]
            .clone()
    };
    let c = [[0.0, 0.0], [8.0, 0.0], [8.0, 6.0], [0.0, 6.0]];
    for k in 0..4 {
        wall(c[k], c[(k + 1) % 4]);
    }
    let middle = wall([4.0, 0.0], [4.0, 6.0]);
    let door = run(
        "archbuilder.door.place",
        json!({"wall": middle, "distance": 3.0, "width": 1.0, "height": 2.0}),
    )["insert"]
        .as_str()
        .unwrap()
        .to_owned();
    let mut rooms = Vec::new();
    for (name, x) in [("Living Room", 2.0), ("Bedroom 1", 6.0)] {
        let made = run(
            "archbuilder.room.place",
            json!({"points": [[x, 3.0]], "name": name}),
        );
        rooms.push(made["rooms"][0].as_str().unwrap().to_owned());
    }
    run(
        "archbuilder.property_line.create",
        json!({"points": [[-5.0, -2.0], [15.0, -2.0], [15.0, 8.0], [-5.0, 8.0]]}),
    );
    (env, rooms, door)
}

fn near(value: &Value, wanted: f64) {
    assert!(
        (value.as_f64().unwrap() - wanted).abs() < 0.01,
        "{value} is not {wanted}"
    );
}

#[test]
fn the_ratios_follow_the_plot_and_the_limits() {
    let (env, ..) = house();
    let before = env.dump();
    let report = |env: &Env| {
        env.run("archbuilder.model.ratios", json!({}))
            .unwrap()
            .value
    };
    let now = report(&env);
    // 8.2 by 6.2 at the outer faces on 200 square meters.
    near(&now["plot"], 200.0);
    near(&now["footprint"], 50.84);
    near(&now["coverage"], 0.2542);
    near(&now["ratio"], 0.2542);
    assert_eq!(now["passed"], json!([]));
    env.run(
        "archbuilder.project.set_targets",
        json!({"plot": 100.0, "coverage": 0.4, "ratio": 1.5}),
    )
    .unwrap();
    let now = report(&env);
    near(&now["coverage"], 0.5084);
    assert_eq!(now["passed"], json!(["coverage"]));
    assert!(
        env.run("archbuilder.project.set_targets", json!({"coverage": 4.0}))
            .is_err()
    );
    env.document.undo().wait().unwrap();
    assert_eq!(env.dump(), before);
}

/// A yard that walls enclose is not built over, once the storey has floors that leave it out.
#[test]
fn a_courtyard_is_not_built_over() {
    let env = Env::new();
    let run = |id: &str, p: Value| env.run(id, p).unwrap().value;
    let rectangle = |lo: [f64; 2], hi: [f64; 2]| {
        let c = [lo, [hi[0], lo[1]], hi, [lo[0], hi[1]]];
        for k in 0..4 {
            run(
                "archbuilder.wall.create",
                json!({"start": c[k], "end": c[(k + 1) % 4], "thickness": 0.2}),
            );
        }
    };
    rectangle([0.0, 0.0], [12.0, 12.0]);
    rectangle([4.0, 4.0], [8.0, 8.0]);
    let built = || run("archbuilder.model.ratios", json!({}))["footprint"].clone();
    near(&built(), 12.2 * 12.2);
    run(
        "archbuilder.floor.create",
        json!({"points": [[0.0, 0.0], [12.0, 0.0], [12.0, 12.0], [0.0, 12.0]],
               "holes": [[[4.0, 4.0], [8.0, 4.0], [8.0, 8.0], [4.0, 8.0]]]}),
    );
    near(&built(), 12.2 * 12.2 - 3.8 * 3.8);
}

#[test]
fn the_program_says_what_is_missing_small_or_apart() {
    let (env, ..) = house();
    env.run(
        "archbuilder.project.set_targets",
        json!({"program": [
            {"room": "Bedroom", "count": 1, "area": 20.0, "beside": "Living Room"},
            {"room": "Living Room", "count": 1, "area": 30.0},
            {"room": "Bath", "count": 1},
            {"room": "Living Room", "count": 1, "beside": "Kitchen"}
        ]}),
    )
    .unwrap();
    let lines = env
        .run("archbuilder.model.program", json!({}))
        .unwrap()
        .value["lines"]
        .clone();
    let met: Vec<bool> = lines
        .as_array()
        .unwrap()
        .iter()
        .map(|l| l["met"].as_bool().unwrap())
        .collect();
    assert_eq!(met, [true, false, false, false], "{lines}");
    // 3.8 by 5.8.
    near(&lines[0]["area"], 22.04);
    assert_eq!(lines[1]["small"].as_array().unwrap().len(), 1);
    assert_eq!(lines[3]["apart"].as_array().unwrap().len(), 1);
}

#[test]
fn each_unit_gets_its_share_of_the_plot() {
    let (env, rooms, _) = house();
    for (room, unit) in rooms.iter().zip(["Shop", "Flat 1"]) {
        env.run(
            "archbuilder.property.set",
            json!({"objects": [room], "field": "department", "value": unit}),
        )
        .unwrap();
    }
    let shares = || {
        let query = env.run("archbuilder.model.land_shares", json!({}));
        query.unwrap().value
    };
    let before = shares();
    assert_eq!(before["whole"], 1000);
    assert_eq!(before["units"][0]["share"], 500, "{before}");
    let drawn = || {
        let table = archbuilder_model::figures::table(&env.document.snapshot(), 0.0, "tr");
        table.texts.into_iter().any(|t| t.2.contains("2400"))
    };
    assert!(!drawn());
    env.run(
        "archbuilder.project.set_targets",
        json!({"land_whole": 2400, "land_units": [
            {"department": "Shop", "number": "Z1", "kind": "Shop", "factor": 2.0},
        ]}),
    )
    .unwrap();
    let after = shares();
    let units = after["units"].as_array().unwrap();
    let share = |name: &str| {
        let unit = units.iter().find(|u| u["department"] == name).unwrap();
        unit["share"].as_u64().unwrap()
    };
    assert_eq!((share("Shop"), share("Flat 1")), (1600, 800));
    assert!(drawn());
    let refused = json!({"land_units": [{"department": "Shop", "factor": 0.0}]});
    assert!(env.run("archbuilder.project.set_targets", refused).is_err());
}

#[test]
fn finishes_are_measured_by_room_without_doors() {
    let (env, rooms, _) = house();
    for (field, value) in [("floor_finish", "Parquet"), ("wall_finish", "Paint")] {
        env.run(
            "archbuilder.property.set",
            json!({"objects": rooms, "field": field, "value": value}),
        )
        .unwrap();
    }
    let snapshot = env.document.snapshot();
    let mut schedule = Schedule::new("Rooms", Category::Rooms);
    schedule.fields = [
        "wall_area",
        "opening_area",
        "base_length",
        "width",
        "depth",
        "clear_width",
    ]
    .iter()
    .map(|k| archbuilder_model::schedule::Field::built_in(k))
    .collect();
    let rows = table(&snapshot, &schedule).unwrap().rows;
    let numbers: Vec<f64> = rows[0]
        .cells
        .iter()
        .map(|c| match c {
            Cell::Number(n) => *n,
            other => panic!("{other:?}"),
        })
        .collect();
    let height = (numbers[0] + 2.0) / 19.2;
    for (is, wanted) in numbers
        .iter()
        .zip([19.2 * height - 2.0, 2.0, 18.2, 3.8, 5.8, 3.8])
    {
        assert!((is - wanted).abs() < 1.0e-6, "{numbers:?}");
    }
    let finishes = table(&snapshot, &Schedule::new("Finishes", Category::Finishes))
        .unwrap()
        .rows;
    assert_eq!(finishes.len(), 4);
    let parquet = Cell::Text("Parquet".to_owned());
    let row = finishes.iter().find(|r| r.cells.contains(&parquet));
    let cells = &row.unwrap().cells;
    assert!(cells.contains(&Cell::Number(44.08)), "{cells:?}");
}

#[test]
fn elements_are_numbered_by_a_pattern_in_their_order() {
    let (env, rooms, made) = house();
    let before = env.dump();
    let numbers = |p: Value| -> Vec<(String, String)> {
        env.run("archbuilder.element.renumber", p).unwrap().value["numbers"]
            .as_array()
            .unwrap()
            .iter()
            .map(|g| {
                (
                    g["element"].as_str().unwrap().to_owned(),
                    g["number"].as_str().unwrap().to_owned(),
                )
            })
            .collect()
    };
    let pair = |id: &String, n: &str| (id.clone(), n.to_owned());
    assert_eq!(
        numbers(json!({"kind": "rooms", "pattern": "{level}{n}", "digits": 2})),
        [pair(&rooms[0], "001"), pair(&rooms[1], "002")]
    );
    // Along a line from the right, in tens.
    let along = env
        .run(
            "archbuilder.element.renumber_along",
            json!({"points": [[9.0, 3.0], [0.0, 3.0]], "start": 10, "step": 10}),
        )
        .unwrap()
        .value;
    for (at, room) in [(0, 1), (1, 0)] {
        assert_eq!(along["numbers"][at]["element"], json!(rooms[room]));
        assert_eq!(
            along["numbers"][at]["number"],
            json!(((at + 1) * 10).to_string())
        );
    }
    let door = numbers(json!({"kind": "doors", "pattern": "{room}-{n}"}));
    assert_eq!(door.len(), 1);
    assert_eq!(door[0].0, made);
    assert!(["10-1", "20-1"].contains(&door[0].1.as_str()), "{door:?}");
    assert!(
        env.run("archbuilder.element.renumber", json!({"kind": "windows"}))
            .is_err()
    );
    for _ in 0..3 {
        env.document.undo().wait().unwrap();
    }
    assert_eq!(env.dump(), before);
}

#[test]
fn a_key_table_gives_every_room_of_a_name_its_finishes() {
    let (env, rooms, _) = house();
    let before = env.dump();
    let finish = |room: &str| {
        let snapshot = env.document.snapshot();
        let mut schedule = Schedule::new("Rooms", Category::Rooms);
        schedule.fields = vec![archbuilder_model::schedule::Field::built_in("floor_finish")];
        table(&snapshot, &schedule)
            .unwrap()
            .rows
            .iter()
            .find(|r| r.elements.iter().any(|e| e.to_string() == room))
            .unwrap()
            .cells[0]
            .display()
    };
    let save = |value: &str, apply: bool| {
        env.run(
            "archbuilder.key_table.save",
            json!({"name": "Finishes", "category": "rooms", "by": "name",
                   "columns": ["floor_finish"], "apply": apply,
                   "rows": [{"key": "Bedroom", "values": [value]}]}),
        )
        .unwrap()
        .value["changed"]
            .clone()
    };
    let untouched = finish(&rooms[0]);
    assert_eq!(save("Parquet", true), json!(1), "Bedroom 1 has the key");
    assert_eq!(finish(&rooms[1]), "Parquet");
    assert_eq!(finish(&rooms[0]), untouched);
    // The table is kept once under its name, and the model follows when it is applied.
    assert_eq!(save("Cork", false), json!(0));
    assert_eq!(finish(&rooms[1]), "Parquet");
    let apply = || {
        env.run("archbuilder.key_table.apply", json!({"name": "finishes"}))
            .unwrap()
            .value["changed"]
            .clone()
    };
    assert_eq!(apply(), json!(1));
    assert_eq!(finish(&rooms[1]), "Cork");
    assert!(
        env.run(
            "archbuilder.key_table.save",
            json!({"name": "Areas", "category": "rooms", "by": "name", "columns": ["area"],
                   "rows": []}),
        )
        .is_err(),
        "an area is worked out"
    );
    assert!(
        env.run("archbuilder.key_table.apply", json!({"name": "Areas"}))
            .is_err()
    );
    for _ in 0..3 {
        env.document.undo().wait().unwrap();
    }
    assert_eq!(env.dump(), before);
}

#[test]
fn the_parking_and_the_shelter_follow_the_use_of_the_units() {
    let (env, rooms, _) = house();
    for (room, unit) in rooms.iter().zip(["Dükkân", "Daire 1"]) {
        env.run(
            "archbuilder.property.set",
            json!({"objects": [room], "field": "department", "value": unit}),
        )
        .unwrap();
    }
    let needs = || {
        let query = env.run("archbuilder.model.code_needs", json!({}));
        query.unwrap().value
    };
    let before = needs();
    // A dwelling under 80 square meters and a shop: one stall each.
    assert_eq!(before["stalls"], 2, "{before}");
    assert_eq!(before["rows"][0]["usage"], "dwelling");
    assert_eq!(before["rows"][0]["people"], 2);
    assert_eq!(before["shelter"], Value::Null);
    env.run(
        "archbuilder.project.set_targets",
        json!({"land_units": [{"department": "Dükkân", "usage": "hall"}]}),
    )
    .unwrap();
    let after = needs();
    assert_eq!(after["rows"][1]["usage"], "hall", "{after}");
    let table = archbuilder_model::figures::table(&env.document.snapshot(), 0.0, "tr");
    assert!(
        table
            .texts
            .into_iter()
            .any(|t| t.2.contains("Otopark ve sığınak"))
    );
    let refused = json!({"land_units": [{"department": "Dükkân", "usage": "moon"}]});
    assert!(env.run("archbuilder.project.set_targets", refused).is_err());
}
